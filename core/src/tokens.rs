//! Tickets for the public server, so that nobody between a player and the server can read or
//! change what they send each other.
//!
//! Every packet is encrypted with keys from a connect token, which only the server can make, as
//! only it knows its secret key. Without tokens, everyone uses the key of all zeros, which anyone
//! can read and change packets with. The key is new every time the server starts, so it's never
//! stored anywhere, and tokens from before a restart stop working.
//!
//! The website asks for tokens here for each player who joins, and passes them on over HTTPS
//! (`deploy/nginx.conf`). This port has to stay reachable only by the website: tokens hold the
//! keys in the clear.

use std::{
    io::{self, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    sync::Arc,
    thread,
    time::Duration,
};

use bevy::prelude::*;
pub use lightyear::netcode::Key;
use lightyear::netcode::{ConnectToken, try_generate_key};

use crate::net::{PROTOCOL, Ticket};

/// Where tokens are handed out: this many ports after the game's.
pub const PORT_AFTER_GAME: u16 = 2;

/// What the website asks for.
pub const PATH: &str = "/browsers/token";

/// How long a token can wait to be used. On the website, the token comes before the game
/// downloads.
pub const EXPIRES_SECONDS: i32 = 10 * 60;

/// Seconds without a word from the server before a player gives up. The same as without tokens.
const TIMEOUT_SECONDS: i32 = 5;

/// The longest a request may take to arrive, or the answer to leave.
const PATIENCE: Duration = Duration::from_secs(2);

/// Makes the tokens.
#[derive(Clone)]
pub struct Tokens {
    key: Key,
    /// Where the desktop game joins.
    udp: SocketAddr,
    /// Where browsers join.
    browsers: SocketAddr,
}

impl Tokens {
    pub fn new(udp: SocketAddr, browsers: SocketAddr) -> Result<Self, String> {
        let key = try_generate_key().map_err(|error| format!("no secret key: {error}"))?;
        Ok(Self { key, udp, browsers })
    }

    /// For the server, to read what players send.
    pub fn key(&self) -> Key {
        self.key
    }

    /// A ticket for one player, through the browser's way in or the desktop game's.
    pub fn ticket(&self, browser: bool) -> Result<Ticket, String> {
        let address = if browser { self.browsers } else { self.udp };
        // Each connection needs a number of its own. Lightyear gets this from the system.
        let client_id = try_generate_key().map_err(|error| error.to_string())?;
        let client_id = u64::from_le_bytes(client_id[..8].try_into().expect("8 bytes"));
        let token = ConnectToken::build(address, PROTOCOL, client_id, self.key)
            .expire_seconds(EXPIRES_SECONDS)
            .timeout_seconds(TIMEOUT_SECONDS)
            .generate()
            .and_then(|token| Ok(token.try_into_bytes()?))
            .map_err(|error| error.to_string())?;
        Ok(Ticket {
            address,
            token: token.to_vec(),
        })
    }

    /// Hands out tokens to whoever asks at this port, until the program ends.
    pub fn serve(self, listener: TcpListener) {
        info!("Tokens for joining at {:?}", listener.local_addr().ok());
        serve(listener, 1, move |path| {
            // Such as the list of rooms: here's just one match.
            if !path.starts_with(PATH) {
                return (MISSING, String::new());
            }
            // With `udp` in the path for the desktop game.
            match self.ticket(!path.contains("udp")) {
                Ok(ticket) => (OK, ticket.to_text()),
                Err(error) => {
                    error!("Can't make a token: {error}");
                    (BROKEN, String::new())
                }
            }
        });
    }
}

/// What an answer starts with.
pub type Status = &'static str;
pub const OK: Status = "200 OK";
pub const MISSING: Status = "404 Not Found";
pub const BROKEN: Status = "500 Internal Server Error";

/// Answers what nginx passes on, with what `answer` says to a path, until the program ends. As
/// many at once as there are threads.
pub fn serve(
    listener: TcpListener,
    threads: usize,
    answer: impl Fn(&str) -> (Status, String) + Send + Sync + 'static,
) {
    let (listener, answer) = (Arc::new(listener), Arc::new(answer));
    for _ in 0..threads {
        let (listener, answer) = (listener.clone(), answer.clone());
        thread::spawn(move || {
            for stream in listener.incoming() {
                let answered = stream.and_then(|stream| respond(stream, &*answer));
                if let Err(error) = answered {
                    debug!("Can't answer the website: {error}");
                }
            }
        });
    }
}

/// One request. Only GET.
fn respond(mut stream: TcpStream, answer: &dyn Fn(&str) -> (Status, String)) -> io::Result<()> {
    stream.set_read_timeout(Some(PATIENCE))?;
    stream.set_write_timeout(Some(PATIENCE))?;
    let mut request = Vec::new();
    let mut buffer = [0; 512];
    while !request.windows(4).any(|it| it == b"\r\n\r\n") {
        let read = stream.read(&mut buffer)?;
        if read == 0 || request.len() > 4096 {
            break;
        }
        request.extend_from_slice(&buffer[..read]);
    }
    let first_line = request
        .split(|&byte| byte == b'\n')
        .next()
        .unwrap_or_default();
    let first_line = String::from_utf8_lossy(first_line);
    let (status, body) = match first_line.split_whitespace().collect::<Vec<_>>()[..] {
        ["GET", path, _] => answer(path),
        _ => ("400 Bad Request", String::new()),
    };
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/plain\r\nCache-Control: no-store\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )?;
    stream.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(at: SocketAddr, request: &[u8]) -> String {
        let mut stream = TcpStream::connect(at).unwrap();
        stream.write_all(request).unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        answer
    }

    /// Each answer is a working token for the right way in, and a new one every time.
    #[test]
    fn tokens_are_handed_out() {
        let udp: SocketAddr = "203.0.113.7:5888".parse().unwrap();
        let browsers: SocketAddr = "203.0.113.7:5889".parse().unwrap();
        let tokens = Tokens::new(udp, browsers).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = listener.local_addr().unwrap();
        tokens.serve(listener);

        let mut seen = Vec::new();
        for (path, expected) in [
            ("/browsers/token", browsers),
            ("/browsers/token?udp", udp),
            ("/browsers/token", browsers),
        ] {
            let answer = ask(
                at,
                format!("GET {path} HTTP/1.0\r\nHost: x\r\n\r\n").as_bytes(),
            );
            let (head, body) = answer.split_once("\r\n\r\n").unwrap();
            assert!(head.starts_with("HTTP/1.1 200 OK"), "{head}");
            assert!(head.contains("Cache-Control: no-store"));
            let ticket = Ticket::from_text(body).unwrap();
            assert_eq!(ticket.address, expected);
            assert!(ConnectToken::try_from_bytes(&ticket.token).is_ok());
            assert!(!seen.contains(&ticket.token));
            seen.push(ticket.token);
        }
        for nonsense in [
            &b"POST / HTTP/1.1\r\n\r\n"[..],
            b"\xff\xfe\r\n\r\n",
            b"GET\r\n\r\n",
        ] {
            assert!(ask(at, nonsense).starts_with("HTTP/1.1 400"));
        }
        // Someone who says nothing doesn't keep the others waiting for long.
        let _silent = TcpStream::connect(at).unwrap();
        let answer = ask(at, b"GET /browsers/token HTTP/1.0\r\n\r\n");
        assert!(answer.starts_with("HTTP/1.1 200 OK"));
    }
}
