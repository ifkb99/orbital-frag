# Implementation phases

How we get from `PLAN.md` to the MVP. `PLAN.md` stays the idea list; this file is the build order.

**The question the MVP answers:** is Quake-style movement fun when "down" is whichever asteroid you're magnetised to?

**How it should feel:** fast and in control. When you fly off into space, it was your mistake or your trick, never the game's fault.

## Stack

| Piece | Choice | Why |
|---|---|---|
| Engine | Bevy 0.20 | Latest release, and the crates below all target it |
| Physics | avian3d 0.8 | Native to Bevy; explosions and recoil are plain impulses on a body |
| Networking | lightyear 0.31 (added in Phase 3) | Its `avian_3d` example is already predicted, server-authoritative physics characters |

All three compile together natively. Running lightyear's own example is the first step of Phase 3.

**Networking fallback:** bevy_replicon, with each player's machine in charge of its own movement. Simpler, easy to cheat, fine on a LAN.

## Rules for all the code

These keep networking an addition in Phase 3 instead of a rewrite.

- Game simulation runs at a fixed tick rate. Rendering interpolates between ticks.
- Keyboard and mouse write to a per-player input component. The simulation only reads that component, never the devices.
- The input component holds where the player is looking, not how far the mouse moved.
- Anything the simulation remembers between ticks (boots state, up direction, on the ground, weapon cooldowns) is a component on the player, and timers count ticks. Networking has to rewind and replay all of it.
- There is no world "up". Each player has their own up direction, and movement and camera are built from it.
- Players are physics bodies with rotation locked. Jumps, recoil and explosions all just change velocity.
- Every tuning number lives in one place and can be changed while the game runs.
- Match settings (gravity falloff, round time, lives) belong to the server and are sent to players when they join. Personal settings (mouse speed, field of view) stay local.
- The browser build keeps compiling from Phase 0 on, because that's what friends play. So the simulation can't rely on threads, files or the system clock, and no important action goes on Ctrl (Ctrl+W closes the tab).

## Phase 0: Foundation (built)

- Bevy, avian3d and lightyear compile together (lightyear is then left out until Phase 3)
- A window opens with a lit scene
- Three sphere asteroids of different sizes, plus a starfield so motion is readable
- Modules laid out: arena, player, input, camera, tuning
- The same scene compiles to WASM and opens in a browser
- Logging: each desktop run writes a file in `logs/`, including crashes and a frame-timing report every 5 seconds. Browser runs log to the browser console.
- Frames are paced by the game, with a frame rate cap, instead of plain vsync

**Done when:** the game runs without errors and you can look around the arena with a free camera.

**To run it:** `cargo run --features dev` on the desktop. For the browser, `web/build.sh`, then `python3 -m http.server --directory web 8000` and open http://localhost:8000.

## Phase 1: Movement (single player) (built)

The core of the game, so it gets the most iteration.

- First-person camera that turns smoothly as your up direction changes
- Mag boots on/off, pulling you towards the nearest asteroid surface
- Pull that is full strength at ground level and fades with height (see "Gravity" below)
- **Tabled:** look-directed pull (see "Look-directed pull" below)
- Ground movement, jumping, air strafing and bunny hopping
- Momentum fully kept when the boots are off
- On-screen speed, boots state and distance to the nearest asteroid
- Sliders for every movement number, shown when you press Esc. Save writes them to `server.toml`, which is loaded on the next start.
- Automated tests play the movement without a window

**Watch for:** on a small sphere, going fast enough throws you off the surface. The limit is about `sqrt(pull x radius)`: with the default pull of 25 m/s² and a 30 m asteroid, roughly 27 m/s. That relationship decides whether bunny hopping launches you into space or sticks you to the ground, so pull and asteroid size are tuned together. Fading pull makes leaving easier still.

### Gravity

`pull = surface pull x (radius / (radius + height)) ^ falloff`, never dropping below a small minimum.

- Every asteroid has the same pull at ground level, so running and jumping feel the same everywhere.
- Bigger asteroids reach further, with no extra rule needed.
- The minimum is what keeps "boots on always brings you back" true, together with a little drag high up. Without drag, coming in sideways could leave you orbiting forever.
- **Server option:** falloff is a slider, not a list of modes. Any number from 0 up works, including in-between values like 1.4. The named values are only suggestions, written as comments in the server config file:

```toml
# How quickly an asteroid's pull fades with height. Any number from 0 up.
#   0.0  constant: the same pull at every height
#   1.0  gentle: a third of the pull, 60 m above a 30 m asteroid
#   2.0  realistic: a ninth of the pull, 60 m above a 30 m asteroid
gravity_falloff = 1.0
```

### Look-directed pull (tabled)

Not being worked on. The notes stay here in case we pick it up again.

The idea: past a certain distance, looking towards one asteroid pulls you there more than the others. Close to a surface, the nearest asteroid always wins, so looking around in a fight never moves you.

Two versions to try:

- **A. Pick one:** looking changes *which* asteroid pulls you. Clear and easy to read.
- **B. Blend:** every asteroid pulls at once, and the ones you look at pull harder. Lets you bend your path, but it's harder to tell what is pulling you.

Start with nearest-only, then A, then B. All three sit behind one "what is pulling this player" function, so swapping them is cheap.

Things to get right:

- Looking changes the pull, which changes "up", which turns the camera. Re-levelling must roll the view around your aim and never move the aim itself, or the two will chase each other.
- It shouldn't flicker between two asteroids when you look between them.
- The player needs to see which asteroid has them, such as a highlight or a HUD marker.
- How far out it starts, and whether that is also a server option.

**Done when:** you play it and crossing between asteroids is fun with no weapons and no enemies. **We stop here until that's true.**

## Phase 2: Weapons (single player) (built)

- Rocket launcher: projectile, splash damage, knockback falling off with distance, rocket jumping
- Shotgun: instant-hit spread, strong recoil that works as propulsion in space
- Health, death, respawn, and dummies to shoot at
- Basic feedback: crosshair, hit marker, muzzle flash, explosion
- Sliders for every weapon number, next to the movement ones
- Leaving the arena counts as dying

How it works, where that wasn't obvious:

- Both weapons share one cooldown, so switching never shoots faster.
- Rockets fly exactly where you aim and ignore your own speed, as in Quake.
- The shotgun's pattern is the same every shot, so it rewards aim and never luck.
- Recoil is the same with the boots on or off. On the ground, friction eats most of it.
- Health doesn't come back until you respawn (see open decision 6).

Starting numbers, measured by the automated tests' simulation at the default settings:

| | Rocket launcher | Shotgun |
|---|---|---|
| Kills a standing target 3 m away in | 1.0 s | 0.9 s |
| Damage in one shot | 90 direct, fading to 0 at 5 m | 96 up to 5 m away, 40 at 12 m, 16 at 20 m |
| 5 s of firing in open space | 21 m/s | 54 m/s |
| Jumping off the ground with it | 19 m up, costs 25 health | 6 m up, free |

**Watch for:** the ground curves away quickly. Two players standing on the big asteroid lose sight of each other at around 17 m, and on the smallest at around 12 m, and one hit can knock someone over the horizon. So long shots mostly happen across open space, or from above.

**Done when:** you play it, and both weapons are useful for moving as well as for killing, with neither always the better pick.

## Phase 3: LAN multiplayer (built, needs a test on two real machines)

**To play it:** the address to join is shown on the host's screen.

| | While developing | With the standalone build |
|---|---|---|
| Play, and let others join | `cargo run --features dev -- host` | `orbital-frag host` |
| Join | `cargo run --features dev -- join 192.168.1.20` | `orbital-frag join 192.168.1.20` |
| Host without a window | `cargo run --features dev -- server` | `orbital-frag server` |

The standalone build is the one to copy to another machine: `cargo build --release`, then take `target/release/orbital-frag` (and `server.toml` for whoever hosts). The development build only runs where it was built.

`--port` picks another port (UDP 5888 unless you say otherwise; a firewall on the host has to let it in). `--ping 60 --loss 3` pretends that the connection is bad. Without anything, you play alone with the dummies, which aren't in multiplayer.

How it works:

- Every machine runs the whole game for every player, from everyone's inputs. The host's result is the real one. When yours turns out wrong, the game rewinds a few ticks and replays them with the right inputs, and the screen glides to the new result.
- So you see everyone where they are now, not where they were when their message left. Shots need no lag compensation: what you see is what the host tests.
- The price: when someone else suddenly turns, their message needs time to reach you, so you see them corrected by a little. You are corrected yourself when others push you, and in the rare case that your own input reaches the host too late.
- Only the host decides damage and deaths. It also reports every shot and explosion, for when the message that someone fired got lost.
- The host's `server.toml` and sliders count for everyone. Others see the sliders but can't move them.
- Playing alone is hosting without opening a port, so there is only one version of the game to get right.
- lightyear 0.31 moves players twice in some replays, which showed when the host also plays. `net.rs` works around it; check whether it's still needed when updating lightyear.

Measured by the automated tests, with 60 ms of ping and 3% of messages lost:

- Three players fighting without a break for 45 seconds were all shown the same hits and kills, in the same order. Positions were typically less than 1 mm off, and less than 3 cm in 99% of ticks. The worst single moments, right after an unexpected push, were up to 40 cm for yourself and 2 m for others.
- A shotgun blast at someone flying past at 30 m/s: all 12 pellets ended up in the same place on both machines.
- The time each tick takes and the number of things in memory stayed the same from start to end.

Also tried: two copies of the standalone build on one machine, 10 minutes of moving and shooting with 20 ms of ping and 1% of messages lost. No disconnects, and no slowdown.

Known and left for later:

- When someone quits or crashes, the others see them stand still for a few seconds before they disappear.
- On a bad connection, about 1 in 25 explosions is shown on your screen without having happened: a rocket that seemed to hit someone who just dodged it. It does no damage, and the rocket's real explosion is still shown.
- After losing the connection, you have to start the game again to rejoin. The menu in Phase 4 is the place for that.

**Done when:** two machines on your LAN can fight for 10 minutes with no visible rubber-banding, wrong hits or disconnects.

## Phase 3.5: Public server (built, needs its one-time setup on the VPS)

Play from a browser at https://orbifrag.nyaaa.fun, with nothing to install. `deploy/README.md` has the setup.

- The page offers "Play online" and "Practice alone"
- Two containers: nginx with the compressed page, and the windowless game server behind it
- Browsers talk to the server over WebSocket, through nginx and the Cloudflare Tunnel that the other sites use
- Desktop players can join the same match: `orbital-frag join https://orbifrag.nyaaa.fun`
- Up to 8 players. Whoever comes next is told that the match is full.
- Every push to `main` tests, builds and deploys, as for duke.nyaaa.fun

**Is nginx right for a game server?** For the page, yes. For the game, it's a trade. The usual choice is UDP or WebTransport, where a lost message is simply skipped. nginx and the tunnel can't pass those on, but they do pass on WebSocket, which waits for a lost message to be sent again and holds up everything behind it. So expect short stutters on a bad connection, where LAN play (still UDP) wouldn't have them. Phase 6 is the place to change that, if playtests show that it matters.

Measured with the real containers on a development machine, so without Cloudflare in between:

- Two players with 60 ms of ping and 1% of their messages lost on the way to nginx: both were shown the same hits and the same kill, and were never more than 2 cm apart about where the attacker was.
- The server library held back a tenth of all messages for 40 ms. `vendor/aeronet_websocket` is a copy of it with that fixed, in one line.
- The game server uses about 14% of a processor core when empty and 25% with two players, and 20 MB of memory.
- The page is a 14 MB download the first time, and nothing after that until the next deploy.

**Known and left for later:**

- Anyone with the link can join. There are no accounts, names or passwords.
- There is one match, which never ends (Phase 4) and starts over with every deploy.
- A browser tab in the background stops playing, and is disconnected after a few seconds. Reload the page to come back.

**Done when:** you and a friend on another network play each other by opening the link.

## Phase 3.6: Separate client and server

The server and the client become separate programs that share a core. Today they are one program, and the server carries all of the graphics code without using it.

| Part | What's in it | Depends on |
|---|---|---|
| `core` | The simulation, the settings, what machines tell each other, and the rules for whoever hosts | Nothing that draws, or reads a keyboard |
| `server` | Starts a match without a window, loads `server.toml`, listens for players | `core` |
| `client` | Window, graphics, HUD, keyboard and mouse, joining, the browser page | `core` |

- Neither the client nor the server may use the other. The compiler enforces it, because they are separate packages.
- Playing alone and hosting from your own window stay part of the client. Both need someone to decide hits and deaths, which is why the rules for hosting belong in `core` and not in `server`.
- The server gets smaller and builds faster, because it no longer includes the engine's graphics.

**Done when:** everything works as before, with the same tests passing, and the server builds without any graphics code.

## Phase 4: Match rules

- Match flow: waiting, countdown, playing, results, restart
- 10-minute timer and X lives each
- Kill credit, including for knocking someone out of bounds
- Spawn points away from enemies
- HUD: health, lives, timer, scoreboard
- Simple menu: host, join, quit

**Done when:** a full match runs from menu to results to rematch without restarting the game.

## Phase 5: Playtest and finish the MVP

- Play with real people, watch what they never use, and fix causes before tuning numbers
- Basic sound: weapons, boots on/off, hits, speed
- Release build that others on the LAN can run

**Done when:** a group finishes a match and wants another.

## Phase 6: Better online play (after the MVP)

Phase 3.5 made it possible to play in a browser. This makes it good. Nothing here blocks the MVP.

- Browser basics: sensible behaviour when the tab loses focus, rejoining without reloading, a smaller download
- Performance pass, since a browser runs the physics on a single thread
- Check which browsers work
- WebTransport instead of WebSocket, if lost messages turn out to hurt. It needs a UDP port on the VPS that's open to everyone and a certificate of its own, because it can't go through nginx or the tunnel.

**Done when:** a friend on another network opens a link and finishes a match against someone on the desktop version.

**p2p later:** browsers can't accept connections, so p2p needs WebRTC, which lightyear 0.31 doesn't include, plus a small server to introduce players to each other. Revisit it if lightyear gains WebRTC, or if running a server becomes a burden.

## Later features

In suggested order. Each one changes movement, so each gets its own try-it-and-see pass.

1. Jump pak: short bursts of acceleration
2. Grapple hook: asteroids first, then players (harder over a network)
3. Scroll wheel for magnet strength
4. More maps and weapons, finding LAN games automatically

**Not in the MVP:** polish for online play (Phase 6), bots, accounts, progression, gamepad support, art beyond simple shapes.

## Decided

- **Drifting away:** boots pull from any distance, so turning them on always brings you back. Going far outside the arena kills you.
- **Camera with boots off:** you keep your orientation and look freely in any direction. It only re-levels when the boots are on.
- **Gravity:** full strength at ground level and weaker with distance. How quickly it fades is a server setting: a free number on a slider, with suggested values in the config file's comments.
- **Steering with boots off:** none. Only guns, and later the jump pak and grapple, change your path. Air strafing needs the boots on.

## Open decisions

Each has a default, so none of them blocks Phase 0.

| # | Decision | Default | Needed by |
|---|---|---|---|
| 1 | How does look-directed pull work? | Start with nearest-only, then try picking one asteroid by looking at it | Tabled |
| 2 | Is ammo limited? | Unlimited, limited by fire rate, so recoil is always available as a way to move | Phase 2 |
| 3 | Does your own rocket hurt you? | Yes, at reduced damage, like Quake | Phase 2 |
| 4 | How many lives, and who wins at 10 minutes? | 5 lives. Last one standing wins; on time, most lives left, then most kills. | Phase 4 |
| 5 | How many players? | Design for 2 to 8 | Phase 3 |
| 6 | Does health come back during a life? | No, for now. There are no pickups in the MVP, so every rocket jump costs you for good. Options: slow recovery, health for kills, or cheaper rocket jumps. | Phase 4 |
