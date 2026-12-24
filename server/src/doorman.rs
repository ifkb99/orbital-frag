//! Runs a server with several rooms: starts and stops them, one program each (`room.rs`), and
//! hands out tickets for them. A ticket already says where to go, so whoever has one goes
//! straight there. The doorman never sees a match.
//!
//! Everything happens in one loop, one [`Event`] after the other. So two people who ask at the
//! same moment can't get in each other's way.

use std::{
    io::{BufRead, BufReader, Write},
    net::{Ipv4Addr, TcpListener},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread,
    time::{Duration, Instant},
};

use bevy::prelude::*;
use orbifrag_core::{
    browsers,
    command_line::check_port,
    config::RoomLimits,
    host::MOST_PLAYERS,
    logging,
    maps::Files,
    net::{PROTOCOL, Trouble},
    tokens::{self, BROKEN, MISSING, OK, Status, Tokens},
};

use crate::{
    room::{Report, write_key},
    rooms::{NAMES, Refusal, Rooms, Slot, Todo},
};

/// Each room has the game's port, and the next one for browsers.
const PORTS_EACH: u16 = 2;

/// How long someone waits for a room to open. That takes a fraction of a second.
const PATIENCE: Duration = Duration::from_secs(5);

/// How long rooms get to say goodbye. Docker gives us 10 seconds in all.
const GOODBYE: Duration = Duration::from_secs(5);

/// How often to look whether there's something to do when nothing happens.
const PAUSE: Duration = Duration::from_millis(250);

/// How often to look for new maps.
const LOOK_EVERY: Duration = Duration::from_secs(1);

/// How many can ask at once. Someone who waits for a room to open keeps one busy.
const COUNTERS: usize = 8;

/// The website passes these on (`deploy/nginx.conf`).
const LIST: &str = "/browsers/rooms";

pub struct Doorman {
    /// Of the first room.
    pub port: u16,
    /// Where browsers can reach this machine.
    pub address: Ipv4Addr,
    pub trouble: Trouble,
    pub limits: RoomLimits,
    /// Whether matches are recorded, which the rooms find out by themselves.
    pub recorded: bool,
    /// The names of the maps that people vote for, as in the settings.
    pub maps: Vec<String>,
}

type Answer = (Status, String);

enum Event {
    /// Someone wants a ticket.
    Ask {
        room: Option<String>,
        browser: bool,
        answer: Sender<Answer>,
    },
    /// Someone wants to know which rooms there are.
    List(Sender<Answer>),
    /// A line from a room's program.
    Said { slot: Slot, run: u32, line: String },
    /// A room's program has ended.
    Ended { slot: Slot, run: u32 },
    /// Ctrl+C, or Docker.
    Stop,
}

/// A room's program.
struct Program {
    child: Child,
    /// Which start this was, as something may still arrive from the one before.
    run: u32,
    /// It stops when this is gone.
    input: Option<ChildStdin>,
}

/// What belongs to a room as long as it's open, whatever happens to its program.
struct Door {
    /// Stays the same after a crash, so that the tickets still work.
    tokens: Tokens,
    /// Empty until the program is ready.
    fingerprint: String,
    program: Option<Program>,
}

/// Someone whose room hasn't opened yet.
struct Waiting {
    slot: Slot,
    browser: bool,
    since: Instant,
    answer: Sender<Answer>,
}

struct Desk {
    settings: Doorman,
    program: PathBuf,
    rooms: Rooms,
    /// For which map a new room starts with.
    files: Files,
    looked: Instant,
    doors: Vec<Option<Door>>,
    waiting: Vec<Waiting>,
    /// How many programs were started.
    runs: u32,
    events: Sender<Event>,
    /// What the website's file says.
    published: Option<(Slot, String)>,
}

impl Doorman {
    /// Until someone stops it.
    pub fn run(self) -> AppExit {
        // Only for the log. There's no game here.
        let mut app = App::new();
        app.add_plugins((logging::log_plugin(), logging::plugin));
        match self.open() {
            Ok((mut desk, events)) => {
                desk.work(events);
                AppExit::Success
            }
            Err(problem) => {
                error!("{problem}");
                AppExit::error()
            }
        }
    }

    /// Finds out whether it can work before opening any room.
    fn open(self) -> Result<(Desk, Receiver<Event>), String> {
        let mut files = Files::new("", self.maps.clone());
        files.look();
        for problem in files.problems() {
            warn!("{problem}");
        }
        let rooms = Rooms::new(self.limits, files.labels());
        let limits = rooms.limits();
        if limits != self.limits {
            warn!(
                "At least {} and at most {} rooms, instead of {} and {}",
                limits.min, limits.max, self.limits.min, self.limits.max
            );
        }
        let ports = PORTS_EACH * limits.max as u16;
        let last = (self.port.checked_add(ports - 1))
            .ok_or_else(|| format!("{ports} ports from {} on are too many", self.port))?;
        for port in self.port..=last {
            check_port(port)?;
        }
        let at = self.port + tokens::PORT_AFTER_GAME;
        let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, at)).map_err(|error| {
            format!("Can't hand out tickets on port {at}: {error}. Try another --port.")
        })?;
        info!(
            "Rooms: {} at least, {} at most, on UDP ports {} to {last}. Tickets on TCP port {at}",
            limits.min, limits.max, self.port
        );
        let (events, received) = mpsc::channel();
        let stop = events.clone();
        ctrlc::set_handler(move || {
            let _ = stop.send(Event::Stop);
        })
        .map_err(|error| format!("Can't notice Ctrl+C: {error}"))?;
        let website = events.clone();
        tokens::serve(listener, COUNTERS, move |path| ask(&website, path));
        let desk = Desk {
            program: own_program()?,
            doors: (0..limits.max).map(|_| None).collect(),
            settings: self,
            rooms,
            files,
            looked: Instant::now(),
            waiting: Vec::new(),
            runs: 0,
            events,
            published: None,
        };
        Ok((desk, received))
    }
}

/// This program, for the rooms. On Linux that's the one that runs, even if its file was
/// replaced by a newer one in the meantime, which might not understand us.
fn own_program() -> Result<PathBuf, String> {
    if cfg!(target_os = "linux") {
        return Ok("/proc/self/exe".into());
    }
    std::env::current_exe().map_err(|error| format!("Can't find this program: {error}"))
}

/// Passes a request on to the loop, and waits for what it says.
fn ask(events: &Sender<Event>, path: &str) -> Answer {
    let (answer, answered) = mpsc::channel();
    let (path, query) = path.split_once('?').unwrap_or((path, ""));
    let event = if path == LIST {
        Event::List(answer)
    } else if path != tokens::PATH {
        return (MISSING, String::new());
    } else {
        let words = || query.split('&');
        Event::Ask {
            room: words()
                .find_map(|it| it.strip_prefix("room="))
                .map(Into::into),
            browser: !words().any(|it| it == "udp"),
            answer,
        }
    };
    let sent = events.send(event).ok();
    // The loop gives up first, and says so.
    sent.and_then(|()| answered.recv_timeout(PATIENCE * 2).ok())
        .unwrap_or_else(|| refuse(Refusal::Trouble))
}

/// The page and the game explain what it means, so this is only which one. Not 404: that's what
/// a website without a game says.
fn refuse(refusal: Refusal) -> Answer {
    match refusal {
        Refusal::Full => ("409 Conflict", "full\n".into()),
        Refusal::Gone => ("410 Gone", "gone\n".into()),
        Refusal::Trouble => ("503 Service Unavailable", "trouble\n".into()),
    }
}

impl Desk {
    fn work(&mut self, events: Receiver<Event>) {
        self.publish();
        loop {
            self.tend();
            match events.recv_timeout(PAUSE) {
                Ok(Event::Stop) => break,
                Ok(event) => self.handle(event),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        self.stop();
    }

    fn handle(&mut self, event: Event) {
        let now = Instant::now();
        match event {
            Event::Ask {
                room,
                browser,
                answer,
            } => match self.rooms.pick(room.as_deref(), now) {
                Ok(slot) => self.waiting.push(Waiting {
                    slot,
                    browser,
                    since: now,
                    answer,
                }),
                // Whoever asked may have given up, here and below.
                Err(refusal) => _ = answer.send(refuse(refusal)),
            },
            Event::List(answer) => _ = answer.send((OK, self.list(now))),
            Event::Said { slot, run, line } => {
                let Some(door) = self.door_of(slot, run) else {
                    return;
                };
                let Some(report) = Report::from_line(&line) else {
                    warn!("{} said something strange: {line}", NAMES[slot]);
                    return;
                };
                door.fingerprint = report.fingerprint;
                self.rooms
                    .heard(slot, report.people, report.bots, report.map, now);
                self.publish();
            }
            Event::Ended { slot, run } => {
                if let Some(door) = self.door_of(slot, run) {
                    let ended = door.program.take().map(|mut it| it.child.wait());
                    self.ended(slot, &format!("{ended:?}"));
                }
            }
            Event::Stop => {}
        }
    }

    fn door_of(&mut self, slot: Slot, run: u32) -> Option<&mut Door> {
        let door = self.doors[slot].as_mut()?;
        (door.program.as_ref()?.run == run).then_some(door)
    }

    fn ended(&mut self, slot: Slot, how: &str) {
        let name = NAMES[slot];
        match self.rooms.ended(slot, Instant::now()) {
            Some(pause) => {
                error!("{name} stopped by itself ({how}). Starting it again in {pause:?}");
                if let Some(door) = &mut self.doors[slot] {
                    door.fingerprint.clear();
                }
            }
            None => {
                info!("{name} is closed");
                self.doors[slot] = None;
            }
        }
    }

    /// Opens and closes rooms, and gives tickets to those who waited for one.
    fn tend(&mut self) {
        if self.looked.elapsed() > LOOK_EVERY {
            self.looked = Instant::now();
            if self.files.look().is_some() {
                self.rooms.set_maps(self.files.labels());
            }
        }
        for todo in self.rooms.tend(Instant::now()) {
            match todo {
                Todo::Start(slot) => {
                    if let Err(problem) = self.start(slot) {
                        self.ended(slot, &problem);
                    }
                }
                Todo::Close(slot) => {
                    info!("{} was empty for long enough", NAMES[slot]);
                    if let Some(Some(program)) = self.doors[slot].as_mut().map(|it| &mut it.program)
                    {
                        program.input = None;
                    }
                }
            }
        }
        for waiting in std::mem::take(&mut self.waiting) {
            let ready = self.rooms.get(waiting.slot).is_some_and(|it| it.is_open());
            let door = self.doors[waiting.slot].as_ref().filter(|_| ready);
            let answer = match door {
                Some(door) => door.ticket(waiting.browser, NAMES[waiting.slot]),
                None if waiting.since.elapsed() > PATIENCE => refuse(Refusal::Trouble),
                None => {
                    self.waiting.push(waiting);
                    continue;
                }
            };
            let _ = waiting.answer.send(answer);
        }
    }

    fn port(&self, slot: Slot) -> u16 {
        self.settings.port + PORTS_EACH * slot as u16
    }

    fn start(&mut self, slot: Slot) -> Result<(), String> {
        let (name, port) = (NAMES[slot], self.port(slot));
        let map = self.rooms.get(slot).map(|it| it.map.clone());
        let map = map.unwrap_or_default();
        let Doorman {
            address, trouble, ..
        } = self.settings;
        let door = match &mut self.doors[slot] {
            Some(door) => door,
            none => none.insert(Door {
                tokens: Tokens::new((address, port).into(), (address, port + 1).into())?,
                fingerprint: String::new(),
                program: None,
            }),
        };
        info!("{name} opens on port {port}, with {}", map.title);
        let mut command = Command::new(&self.program);
        command
            .args(["room", name, &address.to_string(), &map.name])
            .args(["--port", &port.to_string()])
            .args(["--ping", &trouble.ping_ms.to_string()])
            .args(["--loss", &(trouble.loss * 100.0).to_string()])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        // Ctrl+C in a terminal goes to every program in the group. Only we should hear it, and
        // then the rooms can say goodbye.
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0).arg0("orbifrag-server");
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NEW_PROCESS_GROUP: u32 = 0x200;
            command.creation_flags(CREATE_NEW_PROCESS_GROUP);
        }
        let mut child = command.spawn().map_err(|error| error.to_string())?;
        let mut input = child.stdin.take().expect("piped");
        let output = child.stdout.take().expect("piped");
        // If it's gone already, the thread below notices.
        let _ = input.write_all(write_key(&door.tokens.key()).as_bytes());
        self.runs += 1;
        let (run, events) = (self.runs, self.events.clone());
        door.program = Some(Program {
            child,
            run,
            input: Some(input),
        });
        thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                let _ = events.send(Event::Said { slot, run, line });
            }
            let _ = events.send(Event::Ended { slot, run });
        });
        Ok(())
    }

    /// For the page and the game.
    fn list(&self, now: Instant) -> String {
        let rooms = self.rooms.listed(now).map(|(slot, room)| {
            // None of these has a character that JSON would mind. Titles were cleaned.
            format!(
                "{{\"name\": \"{}\", \"map\": \"{}\", \"people\": {}, \"bots\": {}}}",
                NAMES[slot], room.map.title, room.people, room.bots
            )
        });
        let rooms: Vec<_> = rooms.collect();
        format!(
            "{{\"protocol\": \"{PROTOCOL:x}\", \"places\": {MOST_PLAYERS}, \"most_rooms\": {}, \
             \"rooms\": [{}]}}\n",
            self.rooms.limits().max,
            rooms.join(", ")
        )
    }

    /// The same file that a server without rooms writes, about the first room that's open. The
    /// page looks there to see that the server runs, and which version.
    fn publish(&mut self) {
        let open = (self.doors.iter().enumerate()).find_map(|(slot, door)| {
            let fingerprint = &door.as_ref()?.fingerprint;
            (!fingerprint.is_empty()).then(|| (slot, fingerprint.clone()))
        });
        let about = open.or_else(|| self.published.clone()).unwrap_or_default();
        if self.published.as_ref() == Some(&about) {
            return;
        }
        let address = format!("{}:{}", self.settings.address, self.port(about.0) + 1);
        match browsers::publish(
            Path::new(browsers::FILE),
            &address,
            &about.1,
            self.settings.recorded,
        ) {
            Ok(()) => self.published = Some(about),
            Err(error) => error!(
                "Browsers can't join, because {} can't be written: {error}",
                browsers::FILE
            ),
        }
    }

    /// Every room says goodbye and stops. One that doesn't is stopped.
    fn stop(&mut self) {
        info!("Closing all rooms");
        let mut programs: Vec<_> = (self.doors.iter_mut().flatten())
            .filter_map(|door| door.program.take())
            .collect();
        for program in &mut programs {
            program.input = None;
        }
        let since = Instant::now();
        for Program { child, .. } in &mut programs {
            while since.elapsed() < GOODBYE && matches!(child.try_wait(), Ok(None)) {
                thread::sleep(Duration::from_millis(20));
            }
            // Nothing happens if it has already ended.
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Door {
    /// With two more lines: the fingerprint, which browsers need and each room has its own of,
    /// and the room's name, for links to it.
    fn ticket(&self, browser: bool, name: &str) -> Answer {
        match self.tokens.ticket(browser) {
            Ok(ticket) => {
                let ticket = ticket.to_text();
                (OK, format!("{ticket}{}\n{name}\n", self.fingerprint))
            }
            Err(error) => {
                error!("Can't make a ticket: {error}");
                (BROKEN, String::new())
            }
        }
    }
}
