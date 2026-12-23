//! The public server only lets in who has a ticket from its website (the core's `tokens.rs`).
//! Joining by a name, the desktop game asks that website for one over HTTPS. A name without
//! such a website, and an address, are joined as before, with the key everyone knows.

use std::{
    net::{IpAddr, SocketAddr},
    time::Duration,
};

use orbifrag_core::net::Ticket;

use crate::{command_line::find, update::desktop::agent};

/// Where to join, and with what ticket. Waits for the website, up to a few seconds.
pub fn look_up(address: &str, port: u16) -> Result<(SocketAddr, Option<Ticket>), String> {
    let address = address.trim();
    // An IP address, or anything with a port: a machine to join directly.
    if address.parse::<IpAddr>().is_ok() || address.contains(':') {
        return Ok((find(address, port)?, None));
    }
    match ask(&format!("https://{address}/browsers/token?udp")) {
        Answer::Ticket(ticket) => Ok((ticket.address, Some(ticket))),
        Answer::NoWebsite => Ok((find(address, port)?, None)),
        Answer::Trouble(problem) => Err(problem),
    }
}

#[derive(Debug)]
pub enum Answer {
    Ticket(Ticket),
    /// Nothing there hands out tickets.
    NoWebsite,
    /// Something is, but it can't right now.
    Trouble(String),
}

/// What a website says when asked for a ticket at this URL.
pub fn ask(url: &str) -> Answer {
    let answer = agent(Duration::from_secs(5)).get(url).call();
    let text = match answer {
        Ok(mut answer) => answer
            .body_mut()
            .with_config()
            .limit(16 * 1024)
            .read_to_string(),
        // A website, but not one of ours.
        Err(ureq::Error::StatusCode(404)) => return Answer::NoWebsite,
        // From the server's doorman, as below.
        Err(ureq::Error::StatusCode(409)) => {
            return Answer::Trouble("Every room is full. Try again in a few minutes.".into());
        }
        Err(ureq::Error::StatusCode(410)) => {
            return Answer::Trouble("That room has closed.".into());
        }
        Err(ureq::Error::StatusCode(code)) => {
            return Answer::Trouble(format!(
                "The server isn't running right now (its website says {code}). Try again in \
                 a minute."
            ));
        }
        // No website at all, as for a machine at home.
        Err(_) => return Answer::NoWebsite,
    };
    match text.ok().as_deref().and_then(Ticket::from_text) {
        Some(ticket) => Answer::Ticket(ticket),
        None => Answer::Trouble(format!("{url} answered something that isn't a ticket.")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Without asking any website.
    #[test]
    fn addresses_are_joined_directly() {
        for (typed, expected) in [
            ("10.0.0.2", "10.0.0.2:5888"),
            ("10.0.0.2:7000", "10.0.0.2:7000"),
            (" 127.0.0.1 ", "127.0.0.1:5888"),
            ("localhost:7000", "127.0.0.1:7000"),
        ] {
            assert_eq!(
                look_up(typed, 5888),
                Ok((expected.parse().unwrap(), None)),
                "{typed}"
            );
        }
    }

    /// The real website, through Cloudflare, lets the game's own HTTPS ask it something.
    /// Needs the internet: cargo test -p orbifrag -- --ignored the_public_website_answers
    #[test]
    #[ignore = "needs the internet"]
    fn the_public_website_answers() {
        let url = format!("https://{}/browsers/server.json", crate::settings::PUBLIC);
        let mut answer = agent(Duration::from_secs(10)).get(&url).call().unwrap();
        let text = answer.body_mut().read_to_string().unwrap();
        assert!(text.contains("\"fingerprint\""), "{text}");
    }
}
