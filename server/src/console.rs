//! Commands for the running server ([`orbifrag_core::admin`]), from whoever can log in to
//! its machine. They come through a socket file that only the server's own user can use:
//! `orbifrag-server command status` sends one, and `orbifrag-server console` many. When
//! the server runs in a terminal, it also reads them from there.

use std::{
    io::{self, BufRead, IsTerminal, Write},
    path::PathBuf,
    sync::{
        Mutex,
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::Duration,
};

use bevy::prelude::*;
use orbifrag_core::admin;

/// How long a command may take to arrive, and its answer to come.
const PATIENCE: Duration = Duration::from_secs(5);

/// Where the server on this port listens, in the folder it runs in. In the container that's
/// the player's home, as `settings/` is read-only.
pub fn socket(port: u16) -> PathBuf {
    PathBuf::from(format!("orbifrag-{port}.sock"))
}

/// A command, and where its answer goes.
struct Request {
    line: String,
    answer: Sender<String>,
}

#[derive(Resource)]
struct Requests(Mutex<Receiver<Request>>);

/// Takes commands for the server on this port.
pub struct Console {
    pub port: u16,
}

impl Plugin for Console {
    fn build(&self, app: &mut App) {
        let (requests, received) = mpsc::channel();
        #[cfg(unix)]
        match unix::listen(&socket(self.port), requests.clone()) {
            Ok(path) => info!(
                "Takes commands: orbifrag-server command help (through {})",
                path.display()
            ),
            Err(error) => warn!("Can't take commands through a socket: {error}"),
        }
        if io::stdin().is_terminal() {
            thread::spawn(move || read_terminal(&requests));
            info!("Type help for the commands");
        }
        app.insert_resource(Requests(Mutex::new(received)))
            .add_systems(Update, answer);
    }
}

fn answer(world: &mut World) {
    let requests: Vec<Request> = {
        let received = world.resource::<Requests>().0.lock();
        received
            .map(|it| it.try_iter().collect())
            .unwrap_or_default()
    };
    for Request { line, answer } in requests {
        // Whoever asked may have given up.
        let _ = answer.send(admin::run(world, &line));
    }
}

/// Asks the game, and waits for the answer.
fn ask(requests: &Sender<Request>, line: String) -> Option<String> {
    let (answer, answered) = mpsc::channel();
    requests.send(Request { line, answer }).ok()?;
    answered.recv_timeout(PATIENCE).ok()
}

/// Until the terminal closes. The log already shows each answer.
fn read_terminal(requests: &Sender<Request>) {
    for line in io::stdin().lock().lines().map_while(Result::ok) {
        if ask(requests, line).is_none() {
            return;
        }
    }
}

/// Sends one command to the server on this port and prints its answer.
pub fn send(port: u16, line: &str) -> AppExit {
    #[cfg(unix)]
    match unix::send(&socket(port), line) {
        Ok(answer) => {
            println!("{answer}");
            AppExit::Success
        }
        Err(problem) => {
            eprintln!("{problem}");
            AppExit::error()
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (port, line);
        eprintln!("Here, type commands in the server's own window.");
        AppExit::error()
    }
}

/// Sends what's typed, line by line, until the end of input or "exit".
pub fn console(port: u16) -> AppExit {
    println!("Commands for the server on port {port}. help lists them, exit leaves.");
    let stdin = io::stdin();
    loop {
        print!("> ");
        let _ = io::stdout().flush();
        let mut line = String::new();
        match stdin.lock().read_line(&mut line) {
            Ok(0) | Err(_) => return AppExit::Success,
            Ok(_) => {}
        }
        match line.trim() {
            "" => continue,
            "exit" | "quit" => return AppExit::Success,
            line => {
                if let AppExit::Error(_) = send(port, line) {
                    return AppExit::error();
                }
            }
        }
    }
}

#[cfg(unix)]
mod unix {
    use std::{
        fs,
        io::{self, BufRead, BufReader, Read, Write},
        net::Shutdown,
        os::unix::{
            fs::PermissionsExt,
            net::{UnixListener, UnixStream},
        },
        path::{Path, PathBuf},
        sync::mpsc::Sender,
        thread,
    };

    use super::{PATIENCE, Request, ask};

    /// The longest command that's read. Chat lines are much shorter.
    const LONGEST: u64 = 4096;

    /// Only this user may send commands. One left behind by an earlier run goes first.
    pub fn listen(path: &Path, requests: Sender<Request>) -> io::Result<PathBuf> {
        match fs::remove_file(path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        let listener = UnixListener::bind(path)?;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
        thread::spawn(move || {
            for stream in listener.incoming().map_while(Result::ok) {
                // One at a time, so a command always sees what the one before did.
                let _ = serve(stream, &requests);
            }
        });
        Ok(path.canonicalize().unwrap_or_else(|_| path.to_owned()))
    }

    fn serve(mut stream: UnixStream, requests: &Sender<Request>) -> io::Result<()> {
        stream.set_read_timeout(Some(PATIENCE))?;
        stream.set_write_timeout(Some(PATIENCE))?;
        let mut line = String::new();
        BufReader::new((&stream).take(LONGEST)).read_line(&mut line)?;
        let answer = ask(requests, line).unwrap_or_else(|| "The server didn't answer.".into());
        stream.write_all(answer.as_bytes())
    }

    pub fn send(path: &Path, line: &str) -> Result<String, String> {
        let trouble = |error: io::Error| {
            format!(
                "Can't reach the server through {}: {error}\nIs it running, from this folder \
                 and on this port? In the container: docker compose exec server \
                 orbifrag-server command ...",
                path.display()
            )
        };
        let mut stream = UnixStream::connect(path).map_err(trouble)?;
        stream
            .set_read_timeout(Some(PATIENCE * 2))
            .map_err(trouble)?;
        let one_line = line.replace(['\n', '\r'], " ");
        stream
            .write_all(format!("{one_line}\n").as_bytes())
            .map_err(trouble)?;
        stream.shutdown(Shutdown::Write).map_err(trouble)?;
        let mut answer = String::new();
        stream.read_to_string(&mut answer).map_err(trouble)?;
        Ok(answer)
    }

    #[cfg(test)]
    mod tests {
        use std::sync::mpsc;

        use super::*;

        #[test]
        fn a_command_goes_through_the_socket_and_its_answer_comes_back() {
            let folder = std::env::temp_dir().join(format!("orbifrag-{}", std::process::id()));
            fs::create_dir_all(&folder).unwrap();
            let path = folder.join("test.sock");
            // Left behind by an earlier run.
            fs::write(&path, "").unwrap();
            let (requests, received) = mpsc::channel::<Request>();
            listen(&path, requests).unwrap();
            let mode = fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600, "only for this user");
            thread::spawn(move || {
                for Request { line, answer } in received {
                    answer.send(format!("heard {line:?}")).unwrap();
                }
            });
            assert_eq!(send(&path, "bots 2").unwrap(), r#"heard "bots 2\n""#);
            assert_eq!(send(&path, "say a\nb").unwrap(), r#"heard "say a b\n""#);
            fs::remove_dir_all(&folder).unwrap();
            assert!(send(&path, "status").unwrap_err().contains("Is it running"));
        }
    }
}
