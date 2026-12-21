//! The public server only lets in who has a login from its website (the core's `tokens.rs`).
//! Joining by a name, the desktop game asks that website for one over HTTPS. A name without
//! such a website, and an address, are joined as before, with the key everyone knows.

use std::{
    net::{IpAddr, SocketAddr},
    time::Duration,
};

use orbifrag_core::net::Login;

use crate::{command_line::find, update::desktop::agent};

/// Where to join, and with what login. Waits for the website, up to a few seconds.
pub fn look_up(address: &str, port: u16) -> Result<(SocketAddr, Option<Login>), String> {
    let address = address.trim();
    // An IP address, or anything with a port: a machine to join directly.
    if address.parse::<IpAddr>().is_ok() || address.contains(':') {
        return Ok((find(address, port)?, None));
    }
    match ask(address) {
        Answer::Login(login) => Ok((login.address, Some(login))),
        Answer::NoWebsite => Ok((find(address, port)?, None)),
        Answer::Trouble(problem) => Err(problem),
    }
}

enum Answer {
    Login(Login),
    /// Nothing there hands out logins.
    NoWebsite,
    /// Something is, but it can't right now.
    Trouble(String),
}

fn ask(name: &str) -> Answer {
    let url = format!("https://{name}/browsers/token?udp");
    let answer = agent(Duration::from_secs(5)).get(&url).call();
    let text = match answer {
        Ok(mut answer) => answer
            .body_mut()
            .with_config()
            .limit(16 * 1024)
            .read_to_string(),
        // A website, but not one of ours.
        Err(ureq::Error::StatusCode(404)) => return Answer::NoWebsite,
        Err(ureq::Error::StatusCode(code)) => {
            return Answer::Trouble(format!(
                "The server isn't running right now (its website says {code}). Try again in \
                 a minute."
            ));
        }
        // No website at all, as for a machine at home.
        Err(_) => return Answer::NoWebsite,
    };
    match text.ok().as_deref().and_then(Login::from_text) {
        Some(login) => Answer::Login(login),
        None => Answer::Trouble(format!("{name} answered something that isn't a login.")),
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
}
