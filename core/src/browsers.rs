//! Lets browsers join, next to everyone who joins over plain UDP.
//!
//! Browsers can't send plain UDP, but they have WebTransport, which runs on top of it and
//! also skips lost messages. They insist on encryption, so this needs a certificate. They
//! accept a homemade one if the page knows its fingerprint and it's valid for 14 days at
//! most. So we make our own, publish the fingerprint in a file for the page to read, and
//! replace it long before it expires.

use std::{
    fs, io,
    net::{Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use bevy::prelude::*;
use lightyear::prelude::{
    Identity, LinkOf, LinkStart, LocalAddr, Unlink, UnlinkReason, Unlinked,
    server::{NetcodeServer, WebTransportEndpoint},
};
use time::{Duration as Span, OffsetDateTime};

use crate::net::PROTOCOL;

pub const FILE: &str = "browsers/server.json";

/// A day of leeway for players whose clock is wrong, and the longest that browsers allow.
const VALID_FROM: Span = Span::days(-1);
const VALID_FOR: Span = Span::days(14);

/// How long to wait before opening again, for the port to be free.
const PAUSE: Duration = Duration::from_secs(1);

#[derive(Resource, Debug, Clone)]
pub struct Browsers {
    /// Where browsers can reach this machine.
    pub address: Ipv4Addr,
    pub port: u16,
    /// Where to write how to join. The website has to serve it. A room has none: it tells the
    /// doorman, who knows them all.
    pub file: Option<PathBuf>,
    /// Whether matches are recorded, so that the page can say so.
    pub recorded: bool,
    /// A certificate older than this is replaced as soon as nobody is using it.
    pub renew_after: Duration,
}

impl Browsers {
    /// Uses the port after the one for everyone else.
    pub fn new(address: Ipv4Addr, port: u16) -> Self {
        Self {
            address,
            port: port + 1,
            file: Some(FILE.into()),
            recorded: false,
            renew_after: Duration::from_secs(24 * 60 * 60),
        }
    }
}

impl Plugin for Browsers {
    fn build(&self, app: &mut App) {
        app.insert_resource(self.clone())
            .init_resource::<Fingerprint>()
            .add_systems(Update, (open, renew))
            .add_observer(come_in);
    }
}

/// Of the certificate that browsers have to accept. Empty until there is one.
#[derive(Resource, Debug, Default)]
pub struct Fingerprint(pub String);

/// Where browsers arrive. From here they go on to the same server as everyone else.
#[derive(Component)]
struct Door {
    opened: Instant,
}

/// Marks the connection of someone who came in through the [`Door`].
#[derive(Component)]
struct FromBrowser;

fn open(
    browsers: Res<Browsers>,
    doors: Query<(Entity, &Door, Option<&Unlinked>)>,
    mut closed: Local<Option<Instant>>,
    mut current: ResMut<Fingerprint>,
    mut commands: Commands,
) -> Result {
    for (door, _, unlinked) in &doors {
        // Closed to get a new certificate, or because something went wrong.
        if let Some(Unlinked { reason }) = unlinked {
            if !matches!(reason, UnlinkReason::UserRequested(_)) {
                error!("Browsers can't join, trying again: {reason}");
            }
            commands.entity(door).despawn();
            *closed = Some(Instant::now());
        }
    }
    if !doors.is_empty() || closed.is_some_and(|closed| closed.elapsed() < PAUSE) {
        return Ok(());
    }

    let from = OffsetDateTime::now_utc() + VALID_FROM;
    let certificate = Identity::self_signed_builder()
        .subject_alt_names([browsers.address.to_string()])
        .validity_period(from, from + VALID_FOR)
        .build()?;
    let fingerprint = certificate.certificate_chain().as_slice()[0].hash();
    let fingerprint: String = (fingerprint.as_ref().iter())
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let door = commands
        .spawn((
            Name::new("Door for browsers"),
            Door {
                opened: Instant::now(),
            },
            LocalAddr(SocketAddr::new(Ipv4Addr::UNSPECIFIED.into(), browsers.port)),
            WebTransportEndpoint { certificate },
        ))
        .id();
    commands.trigger(LinkStart { entity: door });
    let address = format!("{}:{}", browsers.address, browsers.port);
    let written = browsers.file.as_deref().map(|file| {
        publish(file, &address, &fingerprint, browsers.recorded)
            .map_err(|error| format!("{} can't be written: {error}", file.display()))
    });
    match written {
        Some(Err(problem)) => error!("Browsers can't join, because {problem}"),
        _ => info!("Browsers can join at {address}"),
    }
    current.0 = fingerprint;
    Ok(())
}

/// Replaces the file in one go, so that nobody reads half of it.
pub fn publish(file: &Path, address: &str, fingerprint: &str, recorded: bool) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let new = file.with_extension("new");
    // With the protocol, a page that was opened before an update can tell that it's outdated.
    let text = format!(
        "{{\"address\": \"{address}\", \"fingerprint\": \"{fingerprint}\", \"protocol\": \"{PROTOCOL:x}\", \"recorded\": {recorded}}}\n"
    );
    fs::write(&new, text)?;
    fs::rename(new, file)
}

/// Closing the door throws out everyone who came in through it, so wait until they left.
fn renew(
    browsers: Res<Browsers>,
    doors: Query<(Entity, &Door), Without<Unlinked>>,
    inside: Query<(), With<FromBrowser>>,
    mut commands: Commands,
) {
    for (door, Door { opened }) in &doors {
        if opened.elapsed() > browsers.renew_after && inside.is_empty() {
            commands.trigger(Unlink {
                entity: door,
                reason: UnlinkReason::UserRequested(None),
            });
        }
    }
}

fn come_in(
    new: On<Add<LinkOf>>,
    links: Query<&LinkOf>,
    doors: Query<(), With<Door>>,
    server: Single<Entity, With<NetcodeServer>>,
    mut commands: Commands,
) {
    if links
        .get(new.entity)
        .is_ok_and(|link| doors.contains(link.endpoint))
    {
        commands
            .entity(new.entity)
            .insert((FromBrowser, LinkOf { endpoint: *server }));
    }
}
