//! The real program with several rooms, asked the way the website asks. Whoever joins and plays
//! is tested in the client's `net_tests.rs`, and who gets into which room in `rooms.rs`.
#![cfg(target_os = "linux")]

use std::{
    collections::BTreeSet,
    fs,
    io::{Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream, UdpSocket},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicU16, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

/// A server in a folder of its own.
struct Server {
    child: Child,
    port: u16,
    folder: PathBuf,
}

impl Server {
    fn start(settings: &str) -> Self {
        let _alone = STARTING.lock().unwrap_or_else(PoisonError::into_inner);
        let port = free_ports();
        let folder = std::env::temp_dir().join(format!("orbifrag-doorman-{port}"));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(folder.join("settings")).unwrap();
        fs::write(folder.join("server.toml"), "bots = 0").unwrap();
        fs::write(folder.join("settings/server.toml"), settings).unwrap();
        let child = Command::new(env!("CARGO_BIN_EXE_orbifrag-server"))
            .args(["browsers", "127.0.0.1", "--port", &port.to_string()])
            .current_dir(&folder)
            .stdin(Stdio::null())
            .stderr(fs::File::create(folder.join("log")).unwrap())
            .spawn()
            .unwrap();
        Self {
            child,
            port,
            folder,
        }
    }

    /// The status and the body.
    fn ask(&self, path: &str) -> (u16, String) {
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port + 2)).unwrap();
        write!(stream, "GET {path} HTTP/1.0\r\n\r\n").unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        let (head, body) = answer.split_once("\r\n\r\n").unwrap();
        let status = head.split(' ').nth(1).unwrap().parse().unwrap();
        (status, body.into())
    }

    /// The port that a ticket leads to.
    fn ticket(&self, query: &str) -> u16 {
        let (status, body) = self.ask(&format!("/browsers/token{query}"));
        assert_eq!(status, 200, "{body}\n{}", self.log());
        let address = body.lines().next().unwrap();
        address.strip_prefix("127.0.0.1:").unwrap().parse().unwrap()
    }

    fn list(&self) -> String {
        self.ask("/browsers/rooms").1
    }

    fn log(&self) -> String {
        fs::read_to_string(self.folder.join("log")).unwrap()
    }

    /// The programs that this one started.
    fn rooms(&self) -> BTreeSet<u32> {
        let id = self.child.id();
        let children = fs::read_to_string(format!("/proc/{id}/task/{id}/children"));
        // Whichever thread started them, they're listed there.
        let tasks = fs::read_dir(format!("/proc/{id}/task"))
            .into_iter()
            .flatten();
        let others =
            tasks.filter_map(|task| fs::read_to_string(task.ok()?.path().join("children")).ok());
        (others.chain(children))
            .flat_map(|it| {
                it.split_whitespace()
                    .map(|id| id.parse().unwrap())
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    fn wait(&self, what: &str, mut done: impl FnMut(&Self) -> bool) {
        let since = Instant::now();
        while !done(self) {
            assert!(
                since.elapsed() < Duration::from_secs(20),
                "waited too long for {what}\n{}",
                self.log()
            );
            thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        // The rooms stop by themselves then.
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = fs::remove_dir_all(&self.folder);
    }
}

fn is_running(id: u32) -> bool {
    // Whoever has ended but wasn't asked how is still there, as a zombie.
    fs::read_to_string(format!("/proc/{id}/stat"))
        .is_ok_and(|it| !it.rsplit(')').next().unwrap().trim().starts_with('Z'))
}

fn signal(id: u32, signal: &str) {
    let _alone = STARTING.lock().unwrap_or_else(PoisonError::into_inner);
    let sent = Command::new("sh")
        .args(["-c", &format!("kill -{signal} {id}")])
        .status();
    assert!(sent.unwrap().success());
}

/// Held while looking for free ports, and while starting a program. A new program has a copy of
/// everything that's open here, until it really begins. So with a port that another test was
/// just trying out, that test would talk to nobody instead of to its server.
static STARTING: Mutex<()> = Mutex::new(());

/// Twenty in a row, for as many rooms as any test here has. Below the ones that computers pick
/// for connections by themselves.
fn free_ports() -> u16 {
    static TAKEN: AtomicU16 = AtomicU16::new(0);
    let first = 12_000 + (std::process::id() % 100) as u16 * 200;
    loop {
        let port = first + TAKEN.fetch_add(20, Ordering::Relaxed);
        let is_free = |port| UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port)).is_ok();
        let tickets = TcpListener::bind((Ipv4Addr::UNSPECIFIED, port + 2));
        if (port..port + 20).all(is_free) && tickets.is_ok() {
            return port;
        }
    }
}

#[test]
fn rooms_open_and_have_their_own_tickets() {
    let server = Server::start("rooms_min = 2\nrooms_max = 3");
    let port = server.port;
    // Before the first room says that it's ready, too: the ticket waits for it.
    server.wait("tickets", |it| {
        TcpStream::connect((Ipv4Addr::LOCALHOST, it.port + 2)).is_ok()
    });
    assert_eq!(server.ticket("?udp"), port);
    assert_eq!(server.ticket(""), port + 1);
    assert_eq!(server.ticket("?room=vesta&udp"), port + 2);
    assert_eq!(server.ticket("?room=Vesta"), port + 3);
    assert_eq!(server.rooms().len(), 2);

    let list = server.list();
    for expected in [
        "\"name\": \"Ceres\", \"map\": \"Arch\", \"people\": 0, \"bots\": 0",
        "\"name\": \"Vesta\", \"map\": \"Slingshot\"",
        "\"places\": 8, \"most_rooms\": 3",
    ] {
        assert!(list.contains(expected), "{list}");
    }
    assert!(!list.contains("Pallas"), "{list}");
    assert_eq!(server.ask("/browsers/token?room=pallas").0, 410);
    assert_eq!(server.ask("/browsers/other").0, 404);

    // Each has a certificate of its own, which browsers have to know. And whoever gets a ticket
    // for any room has to know which one it is, for the link to it.
    let about = |query| {
        let ticket = server.ask(&format!("/browsers/token{query}")).1;
        let lines: Vec<_> = ticket.lines().skip(2).map(String::from).collect();
        <[String; 2]>::try_from(lines).unwrap()
    };
    let [first, name] = about("");
    assert_eq!(name, "Ceres");
    let [second, name] = about("?room=vesta&udp");
    assert_eq!(name, "Vesta");
    assert!(first.len() == 64 && second.len() == 64 && first != second);
    // The website's file is about the first one.
    let file = fs::read_to_string(server.folder.join("browsers/server.json")).unwrap();
    assert!(file.contains(&first), "{file}");
    assert!(file.contains(&format!("127.0.0.1:{}", port + 1)), "{file}");

    // Commands go to each by its port, and the key isn't on any command line.
    let command = |port: u16, line: &str| {
        let answer = Command::new(env!("CARGO_BIN_EXE_orbifrag-server"))
            .args(["command", line, "--port", &port.to_string()])
            .current_dir(&server.folder)
            .output()
            .unwrap();
        String::from_utf8(answer.stdout).unwrap()
    };
    assert!(command(port, "status").contains("Map: Arch"));
    assert!(command(port + 2, "status").contains("Map: Slingshot"));
    command(port + 2, "map shoal");
    server.wait("the list to change", |it| it.list().contains("Shoal"));
    for id in server.rooms() {
        let line = fs::read_to_string(format!("/proc/{id}/cmdline")).unwrap();
        assert!(line.split('\0').all(|word| word.len() < 32), "{line}");
    }
    assert!(server.folder.join("logs/vesta").is_dir());
    assert!(server.log().contains("Vesta"));
}

#[test]
fn a_crash_takes_no_other_room_with_it() {
    let server = Server::start("rooms_min = 2\nrooms_max = 2");
    server.wait("both rooms", |it| {
        TcpStream::connect((Ipv4Addr::LOCALHOST, it.port + 2)).is_ok() && it.rooms().len() == 2
    });
    server.ticket("?room=ceres");
    server.ticket("?room=vesta");
    let before = server.rooms();
    let first = *before.first().unwrap();
    signal(first, "KILL");
    server.wait("it to be back", |it| {
        let now = it.rooms();
        now.len() == 2 && !now.contains(&first)
    });
    assert_eq!(server.rooms().intersection(&before).count(), 1);
    assert!(server.log().contains("stopped by itself"));
    // Both are there again, on the same ports.
    server.wait("a ticket for it", |it| {
        it.ask("/browsers/token?room=ceres").0 == 200
    });
    assert_eq!(server.ticket("?room=ceres&udp"), server.port);
}

#[test]
fn a_room_opens_when_someone_wants_to_play() {
    let server = Server::start("rooms_min = 0\nrooms_max = 2");
    server.wait("tickets", |it| {
        TcpStream::connect((Ipv4Addr::LOCALHOST, it.port + 2)).is_ok()
    });
    assert!(server.list().contains("\"rooms\": []"));
    assert_eq!(server.rooms().len(), 0);
    // Both at the same moment, and they still meet.
    let ports: Vec<u16> = thread::scope(|scope| {
        let asking: Vec<_> = (0..2)
            .map(|_| scope.spawn(|| server.ticket("?udp")))
            .collect();
        asking.into_iter().map(|it| it.join().unwrap()).collect()
    });
    assert_eq!(ports, [server.port; 2]);
    assert_eq!(server.rooms().len(), 1);
}

/// However it ends, no room is left behind.
#[test]
fn rooms_stop_with_the_doorman() {
    for how in ["INT", "KILL"] {
        let mut server = Server::start("rooms_min = 3\nrooms_max = 3");
        server.wait("three rooms", |it| {
            it.rooms().len() == 3 && it.list().matches("name").count() == 3
        });
        let rooms = server.rooms();
        let since = Instant::now();
        signal(server.child.id(), how);
        let ended = server.child.wait().unwrap();
        server.wait("the rooms to stop", |_| {
            !rooms.iter().any(|id| is_running(*id))
        });
        // Docker would wait 10 seconds.
        assert!(since.elapsed() < Duration::from_secs(4), "{how}");
        assert_eq!(ended.success(), how == "INT");
        assert!(!server.log().contains("stopped by itself"), "{how}");
    }
}

/// The one program it always was, as on the smallest computers.
#[test]
fn one_room_needs_no_doorman() {
    let server = Server::start("rooms_max = 1");
    let file = server.folder.join("browsers/server.json");
    server.wait("it to start", |_| file.exists());
    assert_eq!(server.ticket("?udp"), server.port);
    assert_eq!(server.ticket(""), server.port + 1);
    // A link to a room leads to the only match there is, and there's no list.
    assert_eq!(server.ticket("?room=vesta&udp"), server.port);
    assert_eq!(server.ask("/browsers/rooms").0, 404);
    assert_eq!(server.rooms().len(), 0);
}
