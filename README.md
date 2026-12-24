# Orbifrag

A fast arena shooter in an asteroid field, for two to four players. Mag boots hold you to whichever asteroid is
nearest; turn them off and you drift with all the speed you had, so the fights happen on the ground, in the air and
in between. A jump pak and a grapple get you across the gaps. You fight with a rocket launcher, a shotgun, a
revolver, and a sledgehammer that hits as hard as you're fast. Bots fill in when friends aren't around.

**Play:** open https://orbifrag.nyaaa.fun in a browser, or download the desktop version for Windows, Linux or Macs
with Apple silicon from there. Both join the same public server. The menu says when a new version is out: the desktop version updates
itself and starts again, and the browser loads the page again.

## Controls

The usual keys. Settings, then Keys, changes them: two for each action, keyboard or mouse.

| Key | |
|---|---|
| WASD | move |
| Space | jump (hold it to keep hopping) |
| Shift | jump pak: a burst where the movement keys point |
| Middle click, C | grapple: hold it to hook on to what you aim at |
| Right click, F | mag boots on and off |
| Left click | shoot. With the sledgehammer: swing, and hold it to keep it out in front of you |
| 1, 2, 3, 4 | rocket launcher, shotgun, revolver, sledgehammer |
| R | reload |
| Q, E | roll, with the boots off |
| Tab | scores |
| Enter, T | chat: Enter sends, Esc closes (in the browser, Esc also opens the menu). Commands start with `/`, as below |
| V | comfort on and off, against motion sickness. It starts on: what it does is in Settings |
| B, G | time trial: start again, ghost on and off |
| Esc | menu |
| F11 | fullscreen |

Commands in the chat:

| Command | |
|---|---|
| `/rtv` | asks for a vote on the map, also during a match. It begins once half of the players have asked, and more than half have to vote for another map |
| `/1` to `/9` | votes for that map. After a match, the number keys do too |
| `/mute NAME` | hides what someone says, `/unmute NAME` shows it again |
| `/help` | lists these |

**Points decide who wins.** A kill is 100, and each one you already have since you last died adds 25: 100, 125, 150 and
so on. Each life you have left is 50.

## Playing with friends

- **Online:** everyone opens the website or joins `orbifrag.nyaaa.fun` in the menu. To get a friend into your room, send them
  the link from the pause menu. It works in a browser, in the menu's address box, and as
  `orbifrag join "https://orbifrag.nyaaa.fun/?room=vesta"`. Type a name on the start screen,
  or the server picks one; a second "Ana" becomes "Ana 2". On Windows and Linux, "Join in the installed game" on the
  website opens the downloaded game, once you've started that yourself.
- **On your own network:** one of you clicks "Host a match" in the menu (or runs `orbifrag host`), and the others
  join the address it shows. The host's firewall has to let in UDP port 5888.
- **Alone:** `orbifrag practice`, with dummies to shoot at. The menu (Esc) can add bots to play against.
- **Time trial:** `orbifrag trial`, or "Time trial" in the menu. Touch every checkpoint, in any order. The clock
  starts when you move. You race the ghost of whoever is just ahead of your best time: one of five bots, or
  yourself once you've beaten them all. Your five best times are kept on your computer.

## Running a server

`orbifrag-server` hosts a match without a window. While anyone is there, bots fill it up to four players, or stay
at a fixed number (`bot_mode`).

```sh
orbifrag-server                        # desktop players, on UDP 5888
orbifrag-server browsers PUBLIC_IP     # browsers too, on UDP 5889
```

The rules are in `server.toml`, and [maps are files](maps/README.md) that anyone can make. [SERVER.md](SERVER.md) explains every setting, how to
change them with a file of your own, and how to run the server with Docker. [deploy/README.md](deploy/README.md)
describes the public server: how it's set up, and how a push to `main` deploys it.

## Building from source

You need Rust 1.100 or newer and, on Linux, the ALSA, udev and Wayland development packages (on Debian:
`libasound2-dev libudev-dev libwayland-dev pkg-config`).

```sh
cargo play               # the game, with the debug menu, in the menu
cargo play practice      # straight into practice
cargo serve              # a server, with the same settings files
cargo test               # everything; the network tests run in real time
```

### On a Mac

The download is for Macs with Apple silicon (M1 or newer). Apple hasn't checked it, so the first start is refused:
open System Settings, Privacy & Security, and click "Open Anyway" next to orbifrag. Or, in Terminal, in the folder
it was unpacked to: `xattr -dr com.apple.quarantine orbifrag`.

To build it yourself, on any Mac, Intel ones too:

```sh
xcode-select --install                                           # Apple's compilers, once
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh   # Rust, once
git clone https://github.com/ifkb99/orbital-frag && cd orbital-frag
downloads/macos.sh
```

The game is then in `target/macos/orbifrag`: start `orbifrag` in that folder, from Finder or Terminal. The folder
is also packed as `target/orbifrag-macos.tar.gz`, the same as the download. A game you build doesn't look for
updates: `git pull` and build again. Everyone needs the same version to play together. `cargo play` works on a Mac
too.

`cargo play` and `cargo serve` build with the `dev` feature, which adds the debug menu: every setting as a slider,
what the bots are thinking, and how long each frame takes. `client/web/build.sh` builds the browser version.

To find out what takes time, a bot can play in your place, built like the downloads:

```sh
cargo fps                       # a match against bots, uncapped, for 30 seconds: how fast it ran
cargo fps join 127.0.0.1        # the same, joined to a server
cargo profile bench             # also what every system cost, as a table at the end
cargo profile-server            # a server that logs that table every 10 seconds
cargo test --profile profile -p orbifrag-core bots_think_this_fast -- --ignored --nocapture
```

The last one times the bots' thinking, and prints a fingerprint of every key they pressed: a change that keeps it
leaves them doing exactly what they did. None of this is in what people download.

## How it's made

- **Rust** with **Bevy** for the game, **avian3d** for physics, and **lightyear** for networking.
- `core/`: everything the game and the server share. Movement, weapons, match rules, the map, bots and networking.
- `client/`: the game itself: what you see and hear, the menu, the desktop and browser versions.
- `server/`: the dedicated server, which builds without any graphics.

Every machine simulates everyone from the keys they press, and the host decides what really happened. When a guess
was wrong, the game rolls back and replays the ticks since. Desktop players connect over plain UDP, and browsers
over WebTransport.

## The plan

- [PHASES.md](PHASES.md): how the game was built, phase by phase, and what comes next.
- [IDEAS.md](IDEAS.md): everything that might come later, ranked by how hard it is.
- [BOTS.md](BOTS.md): research into how bots in other shooters work.
