//! Where to play, as people type or paste it: an address, the name of a server's website, or a
//! link such as `https://orbifrag.nyaaa.fun/?room=vesta`. Desktop only: in a browser, the page
//! around the game reads its own address.
//!
//! A link can come from anyone, so nothing in it is used that isn't a website's name or could
//! be a room's.

use std::net::IpAddr;

use crate::{rooms::is_name, settings::PUBLIC};

/// What links start with that open this game instead of a browser.
const CLICKABLE: &str = "orbifrag://";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// A machine to join directly.
    Machine(String),
    Website(Link),
}

/// A server's website, and maybe a room there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    /// Its name, and a port if it isn't the usual one.
    site: String,
    /// In lower case.
    pub room: Option<String>,
    /// Just a name can also be a machine at home. A whole link can't.
    pub is_whole: bool,
}

impl Place {
    pub fn read(text: &str) -> Result<Self, String> {
        let text = text.trim();
        let (scheme, rest) = match text.split_once("://") {
            Some((scheme, rest)) => (Some(scheme.to_ascii_lowercase()), rest),
            None => (None, text),
        };
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let (site, tail) = rest.split_at(end);
        if site.is_empty() {
            return Err("Type an address, or paste a link.".into());
        }
        let is_whole = scheme.is_some() || !tail.is_empty();
        let direct = site.contains(':') || site.parse::<IpAddr>().is_ok() || is_this_machine(site);
        if !is_whole && direct {
            return Ok(Self::Machine(site.into()));
        }
        let known = scheme.is_none_or(|it| ["https", "http", "orbifrag"].contains(&it.as_str()));
        let allowed = |it: char| it.is_ascii_alphanumeric() || "-.:[]".contains(it);
        if !known || !site.chars().all(allowed) {
            return Err("That isn't a link to a game.".into());
        }
        let query = tail.split('#').next().unwrap_or_default();
        let query = query.split_once('?').map_or("", |(_, query)| query);
        let room = query
            .split('&')
            .find_map(|it| it.strip_prefix("room="))
            .filter(|it| is_name(it))
            .map(str::to_ascii_lowercase);
        Ok(Self::Website(Link {
            site: site.to_ascii_lowercase(),
            room,
            is_whole,
        }))
    }
}

/// Whether this name or address, maybe with a port, is this computer.
fn is_this_machine(site: &str) -> bool {
    let host = match site.rsplit_once(':') {
        Some((host, port)) if port.parse::<u16>().is_ok() => host,
        _ => site,
    };
    let host = host.trim_matches(['[', ']']);
    host.eq_ignore_ascii_case("localhost")
        || host.parse::<IpAddr>().is_ok_and(|it| it.is_loopback())
}

impl Link {
    /// Always over HTTPS, as tickets hold keys. Only a website on this computer, for trying
    /// things out, doesn't need it.
    pub fn url(&self, path: &str) -> String {
        let scheme = match is_this_machine(&self.site) {
            true => "http",
            false => "https",
        };
        format!("{scheme}://{}{path}", self.site)
    }

    /// What to send to a friend.
    pub fn to_share(&self) -> String {
        match &self.room {
            Some(room) => self.url(&format!("/?room={room}")),
            None => self.url("/"),
        }
    }

    /// From a click on a website, which can be anyone's. So it's only ever a website, never a
    /// machine to join directly.
    pub fn from_click(text: &str) -> Option<Self> {
        /// No name of a website is longer.
        const LONGEST: usize = 253;

        let text = text.trim();
        let start = text.get(..CLICKABLE.len())?;
        match Place::read(text).ok()? {
            Place::Website(link) if start.eq_ignore_ascii_case(CLICKABLE) => {
                Some(link).filter(|it| it.site.len() <= LONGEST)
            }
            _ => None,
        }
    }

    /// The opposite of [`Self::from_click`].
    pub fn to_click(&self) -> String {
        let room = self.room.as_ref().map(|it| format!("?room={it}"));
        format!("{CLICKABLE}{}/{}", self.site, room.unwrap_or_default())
    }

    pub fn site(&self) -> &str {
        &self.site
    }

    /// Whether it's our own server.
    pub fn is_public(&self) -> bool {
        self.site == PUBLIC
    }

    pub fn to(&self, room: Option<&str>) -> Self {
        Self {
            room: room.map(str::to_ascii_lowercase),
            is_whole: true,
            ..self.clone()
        }
    }

    /// For the address box: short, and still the same website.
    pub fn without_room(&self) -> String {
        match is_this_machine(&self.site) {
            true => self.url("/"),
            false => self.site.clone(),
        }
    }

    /// For the address box, with the room.
    pub fn typed(&self) -> String {
        match self.room {
            Some(_) => self.to_share(),
            None => self.without_room(),
        }
    }

    pub fn is_same_site(&self, other: &Self) -> bool {
        self.site == other.site
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn website(text: &str) -> Link {
        match Place::read(text) {
            Ok(Place::Website(link)) => link,
            other => panic!("{text}: {other:?}"),
        }
    }

    #[test]
    fn links_are_read_however_they_were_copied() {
        for text in [
            "https://orbifrag.nyaaa.fun/?room=vesta",
            " HTTPS://Orbifrag.Nyaaa.Fun/?room=Vesta\n",
            "http://orbifrag.nyaaa.fun/?room=vesta",
            "orbifrag.nyaaa.fun/?room=vesta",
            "orbifrag.nyaaa.fun?room=vesta",
            "https://orbifrag.nyaaa.fun/index.html?from=chat&room=vesta#top",
        ] {
            let link = website(text);
            assert_eq!(link.to_share(), "https://orbifrag.nyaaa.fun/?room=vesta");
            assert_eq!(link.without_room(), "orbifrag.nyaaa.fun");
            assert!(link.is_whole);
        }
        let name = website("orbifrag.nyaaa.fun");
        assert!(!name.is_whole && name.room.is_none());
        assert_eq!(name.to_share(), "https://orbifrag.nyaaa.fun/");
        assert_eq!(website(&name.to_share()).room, None);
        let there = name.to(Some("Juno"));
        assert_eq!(there.to_share(), "https://orbifrag.nyaaa.fun/?room=juno");
        assert!(there.is_same_site(&name));
    }

    #[test]
    fn addresses_stay_addresses() {
        for text in ["10.0.0.2", "10.0.0.2:7000", "mypc:7000", "localhost", "::1"] {
            assert_eq!(
                Place::read(&format!(" {text} ")),
                Ok(Place::Machine(text.into()))
            );
        }
    }

    /// Only this computer may do without HTTPS.
    #[test]
    fn tickets_only_travel_encrypted() {
        for (text, expected) in [
            ("http://localhost:3003/?room=vesta", "http://localhost:3003"),
            ("http://127.0.0.1:3003", "http://127.0.0.1:3003"),
            ("http://192.168.1.5:3003/", "https://192.168.1.5:3003"),
            (
                "http://localhost.example.com/",
                "https://localhost.example.com",
            ),
            (
                "http://127.0.0.1.example.com/",
                "https://127.0.0.1.example.com",
            ),
        ] {
            assert_eq!(website(text).url(""), expected, "{text}");
        }
        let here = website("http://localhost:3003/?room=vesta");
        assert_eq!(website(&here.without_room()), here.to(None));
    }

    #[test]
    fn clicked_links_only_lead_to_websites() {
        let link = Link::from_click("Orbifrag://orbifrag.nyaaa.fun/?room=Vesta").unwrap();
        assert_eq!(link.to_share(), "https://orbifrag.nyaaa.fun/?room=vesta");
        assert_eq!(link.to_click(), "orbifrag://orbifrag.nyaaa.fun/?room=vesta");
        assert_eq!(Link::from_click(&link.to_click()), Some(link.clone()));
        assert!(link.is_public());
        for other in [
            "orbifrag://example.com/?room=vesta",
            "orbifrag://localhost:3003/",
            "orbifrag://10.0.0.1:5888",
            "orbifrag://orbifrag.nyaaa.fun.example.com/",
            "orbifrag://orbifrag.nyaaa.fun:444/",
        ] {
            let link = Link::from_click(other).unwrap();
            assert!(!link.is_public() && link.is_whole, "{other}");
        }
        for strange in [
            "",
            "orbifrag://",
            "orbifrag:10.0.0.1:5888",
            "orbifrag:orbifrag.nyaaa.fun",
            "10.0.0.1:5888",
            "https://orbifrag.nyaaa.fun/",
            "orbifrag.nyaaa.fun",
            "orbifrag://a b/",
            "orbifrag://x\" host --port 1/",
            "öööööööööööö",
            &format!("orbifrag://{}/", "a".repeat(300)),
        ] {
            assert_eq!(Link::from_click(strange), None, "{strange}");
        }
    }

    #[test]
    fn nothing_strange_gets_through() {
        for text in [
            "",
            "  ",
            "https://",
            "file:///etc/passwd",
            "ftp://example.com/",
            "https://someone@example.com/",
            "https://exa mple.com/",
            "https://example.com\\@evil.com/",
        ] {
            assert!(Place::read(text).is_err(), "{text}");
        }
        for room in [
            "",
            "x",
            "../token",
            "vesta%26udp",
            "ves ta",
            &"a".repeat(21),
        ] {
            let link = website(&format!("https://example.com/?room={room}"));
            assert_eq!(link.room, None, "{room}");
        }
    }
}
