//! The public server only lets in who has a ticket from its website (the core's `tokens.rs`).
//! Joining by a name, the desktop game asks that website for one over HTTPS. A name without
//! such a website, and an address, are joined as before, with the key everyone knows.

use std::{net::SocketAddr, time::Duration};

use orbifrag_core::net::{PROTOCOL, Ticket};
use serde::Deserialize;

use crate::{
    command_line::find,
    link::{Link, Place},
    rooms::{Listing, is_name, title},
    update::desktop::agent,
};

const PATIENCE: Duration = Duration::from_secs(5);

/// The most text to read from a website.
const LARGEST: u64 = 16 * 1024;

/// Where to join.
#[derive(Debug, PartialEq)]
pub struct Found {
    pub host: SocketAddr,
    pub ticket: Option<Ticket>,
    /// Leads to the same room. Only with a ticket.
    pub from: Option<Link>,
}

/// Why that didn't work.
#[derive(Debug, PartialEq)]
pub enum Problem {
    /// The server only plays with another version of the game.
    Version,
    /// The room in the link isn't there any more.
    Gone(String),
    Other(String),
}

impl Problem {
    pub fn text(&self) -> String {
        match self {
            // Usually it's this game that's old. For a few minutes after an update, the server is
            // newer than what can be downloaded.
            Self::Version => "This server has another version of the game. Update first. If no \
                              update is offered, try again in a few minutes."
                .into(),
            Self::Gone(room) => format!("{} has closed.", title(room)),
            Self::Other(text) => text.clone(),
        }
    }
}

/// Where to join, and with what ticket. Waits for the website, up to a few seconds. The port is
/// for machines that are joined directly. If the room has closed, `or_any` room will do.
pub fn look_up(place: &Place, port: u16, or_any: bool) -> Result<Found, Problem> {
    let directly = |address: &str| {
        let host = find(address, port).map_err(Problem::Other)?;
        Ok(Found {
            host,
            ticket: None,
            from: None,
        })
    };
    let link = match place {
        Place::Machine(address) => return directly(address),
        Place::Website(link) => link,
    };
    let nothing = || match link.is_whole {
        true => Err(Problem::Other(format!(
            "There's no game at {}.",
            link.without_room()
        ))),
        false => directly(&link.without_room()),
    };
    // Joining with the wrong version would only say that it can't.
    match version(link) {
        Ok(Some(version)) if version != format!("{PROTOCOL:x}") => return Err(Problem::Version),
        Ok(_) => {}
        // No website at all, as for a machine at home.
        Err(()) => return nothing(),
    }
    let ask_for = |room: Option<&str>| {
        let room = room.map(|it| format!("&room={it}")).unwrap_or_default();
        ask(&link.url(&format!("/browsers/token?udp{room}")))
    };
    let mut room = link.room.as_deref();
    let mut answer = ask_for(room);
    if answer == Answer::Gone && or_any {
        room = None;
        answer = ask_for(room);
    }
    match (answer, room) {
        (Answer::Ticket(ticket, room), _) => Ok(Found {
            host: ticket.address,
            ticket: Some(ticket),
            from: Some(link.to(room.as_deref())),
        }),
        (Answer::NoWebsite, _) => nothing(),
        (Answer::Full, Some(room)) => Err(Problem::Other(format!(
            "{} is full right now.",
            title(room)
        ))),
        (Answer::Full, None) => Err(Problem::Other(
            "Every room is full. Try again in a few minutes.".into(),
        )),
        (Answer::Gone, room) => Err(Problem::Gone(room.unwrap_or("room").into())),
        (Answer::Trouble(problem), _) => Err(Problem::Other(problem)),
    }
}

/// Which protocol the server speaks, if its website says. It's an error if there's no website.
fn version(link: &Link) -> Result<Option<String>, ()> {
    #[derive(Deserialize)]
    struct Server {
        protocol: String,
    }

    let server: Option<Server> = match read(&link.url("/browsers/server.json")) {
        Ok(text) => serde_json::from_str(&text).ok(),
        Err(ureq::Error::StatusCode(_)) => None,
        Err(_) => return Err(()),
    };
    Ok(server.map(|it| it.protocol))
}

/// The rooms there, if it has any.
pub fn rooms(link: &Link) -> Option<Listing> {
    Listing::read(&read(&link.url("/browsers/rooms")).ok()?)
}

fn read(url: &str) -> Result<String, ureq::Error> {
    let mut answer = agent(PATIENCE).get(url).call()?;
    let body = answer.body_mut().with_config().limit(LARGEST);
    body.read_to_string()
}

#[derive(Debug, PartialEq)]
pub enum Answer {
    /// With the room it's for, if the server has any.
    Ticket(Ticket, Option<String>),
    /// Nothing there hands out tickets.
    NoWebsite,
    /// That room, or all of them.
    Full,
    /// There's no such room, or not any more.
    Gone,
    /// Something is there, but it can't right now.
    Trouble(String),
}

/// What a website says when asked for a ticket at this URL.
pub fn ask(url: &str) -> Answer {
    let text = match read(url) {
        Ok(text) => text,
        // A website, but not one of ours.
        Err(ureq::Error::StatusCode(404)) => return Answer::NoWebsite,
        // From the server's doorman, as below.
        Err(ureq::Error::StatusCode(409)) => return Answer::Full,
        Err(ureq::Error::StatusCode(410)) => return Answer::Gone,
        Err(ureq::Error::StatusCode(code)) => {
            return Answer::Trouble(format!(
                "The server isn't running right now (its website says {code}). Try again in \
                 a minute."
            ));
        }
        Err(_) => return Answer::NoWebsite,
    };
    let room = text.lines().nth(3).filter(|it| is_name(it));
    match Ticket::from_text(&text) {
        Some(ticket) => Answer::Ticket(ticket, room.map(Into::into)),
        None => Answer::Trouble(format!("{url} answered something that isn't a ticket.")),
    }
}

#[cfg(test)]
mod tests {
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };

    use super::*;

    /// Without asking any website.
    #[test]
    fn addresses_are_joined_directly() {
        for (typed, expected) in [
            ("10.0.0.2", "10.0.0.2:5888"),
            ("10.0.0.2:7000", "10.0.0.2:7000"),
            (" 127.0.0.1 ", "127.0.0.1:5888"),
            ("localhost:7000", "127.0.0.1:7000"),
            ("localhost", "127.0.0.1:5888"),
        ] {
            let found = look_up(&Place::read(typed).unwrap(), 5888, false).unwrap();
            assert_eq!(found.host, expected.parse().unwrap(), "{typed}");
            assert_eq!((found.ticket, found.from), (None, None));
        }
    }

    /// A website with one room, Ceres, where Vesta is full. Gives back its address.
    fn website(protocol: &str) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let site = format!("http://{}", listener.local_addr().unwrap());
        let server = format!("{{\"address\": \"x\", \"protocol\": \"{protocol}\"}}");
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let mut request = [0; 1024];
                let length = stream.read(&mut request).unwrap_or(0);
                let request = String::from_utf8_lossy(&request[..length]).into_owned();
                let ticket = "10.0.0.9:5888\n00ff\nabc\nCeres\n";
                let (status, body) = match request.split(' ').nth(1).unwrap_or_default() {
                    "/browsers/server.json" => ("200 OK", server.as_str()),
                    "/browsers/token?udp" | "/browsers/token?udp&room=ceres" => ("200 OK", ticket),
                    "/browsers/token?udp&room=vesta" => ("409 Conflict", "full"),
                    path if path.starts_with("/browsers/token") => ("410 Gone", "gone"),
                    _ => ("404 Not Found", ""),
                };
                let length = body.len();
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}"
                );
            }
        });
        site
    }

    #[test]
    fn links_lead_into_rooms() {
        let site = website(&format!("{PROTOCOL:x}"));
        let go = |room: &str, or_any| {
            let place = Place::read(&format!("{site}/{room}")).unwrap();
            look_up(&place, 5888, or_any)
        };
        // The link to the room that it turned out to be.
        for room in ["", "?room=ceres"] {
            let found = go(room, false).unwrap();
            assert_eq!(found.host, "10.0.0.9:5888".parse().unwrap());
            assert!(found.ticket.is_some());
            let link = found.from.unwrap().to_share();
            assert_eq!(link, format!("{site}/?room=ceres"));
        }
        assert_eq!(go("?room=juno", false), Err(Problem::Gone("juno".into())));
        // After the connection was lost, any other will do. But not if it's only full.
        let found = go("?room=juno", true).unwrap();
        assert!(found.from.unwrap().to_share().ends_with("ceres"));
        for or_any in [false, true] {
            let problem = go("?room=vesta", or_any).unwrap_err();
            assert_eq!(problem.text(), "Vesta is full right now.");
        }
    }

    #[test]
    fn another_version_is_noticed_before_joining() {
        let site = website("b17a1f2a600000");
        let place = Place::read(&format!("{site}/?room=ceres")).unwrap();
        assert_eq!(look_up(&place, 5888, false), Err(Problem::Version));
    }

    #[test]
    fn a_link_to_nothing_says_so() {
        // Was free a moment ago.
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr();
        let place = Place::read(&format!("http://{}/", port.unwrap())).unwrap();
        let problem = look_up(&place, 5888, false).unwrap_err();
        assert!(problem.text().contains("no game at"), "{problem:?}");
    }

    /// The real website, through Cloudflare, lets the game's own HTTPS ask it something.
    /// Needs the internet: cargo test -p orbifrag -- --ignored the_public_website_answers
    #[test]
    #[ignore = "needs the internet"]
    fn the_public_website_answers() {
        let url = format!("https://{}/browsers/server.json", crate::settings::PUBLIC);
        let text = read(&url).unwrap();
        assert!(text.contains("\"fingerprint\""), "{text}");
    }
}
