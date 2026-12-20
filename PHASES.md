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

**To run it:** `cargo play` on the desktop. For the browser, `client/web/build.sh`, then `python3 -m http.server --directory client/web 8000` and open http://localhost:8000.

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
| Choose in the menu | `cargo play` | `orbifrag` |
| Play, and let others join | `cargo play host` | `orbifrag host` |
| Join | `cargo play join 192.168.1.20` | `orbifrag join 192.168.1.20` |
| Host without a window | `cargo serve` | `orbifrag-server` |

The standalone build is the one to copy to another machine: `cargo build --profile download -p orbifrag`, then take `target/download/orbifrag` (and `server.toml` for whoever hosts). For hosting without a window, `cargo build --release -p orbifrag-server` makes `target/release/orbifrag-server`. The development build only runs where it was built.

`--port` picks another port (UDP 5888 unless you say otherwise; a firewall on the host has to let it in). `--ping 60 --loss 3` pretends that the connection is bad. Practising alone, there are dummies to shoot at, which aren't in multiplayer.

How it works:

- Every machine runs the whole game for every player, from everyone's inputs. The host's result is the real one. When yours turns out wrong, the game rewinds a few ticks and replays them with the right inputs, and the screen glides to the new result.
- So you see everyone where they are now, not where they were when their message left. Shots need no lag compensation: what you see is what the host tests.
- The price: when someone else suddenly turns, their message needs time to reach you, so you see them corrected by a little. You are corrected yourself when others push you, and in the rare case that your own input reaches the host too late.
- Only the host decides damage and deaths. It also reports every shot and explosion, for when the message that someone fired got lost.
- The host's `server.toml` and sliders count for everyone. Others see the sliders but can't move them.
- Playing alone is hosting without opening a port, so there is only one version of the game to get right.
- lightyear 0.31 moves players twice in some replays, which showed when the host also plays. `join.rs` works around it; check whether it's still needed when updating lightyear.

Measured by the automated tests, with 60 ms of ping and 3% of messages lost:

- Three players fighting without a break for 45 seconds were all shown the same hits and kills, in the same order. Positions were typically less than 1 mm off, and less than 3 cm in 99% of ticks. The worst single moments, right after an unexpected push, were up to 40 cm for yourself and 2 m for others.
- A shotgun blast at someone flying past at 30 m/s: all 12 pellets ended up in the same place on both machines.
- The time each tick takes and the number of things in memory stayed the same from start to end.

Also tried: two copies of the standalone build on one machine, 10 minutes of moving and shooting with 20 ms of ping and 1% of messages lost. No disconnects, and no slowdown.

Known and left for later:

- When someone crashes or loses their connection, the others see them stand still for a few seconds before they disappear.
- On a bad connection, about 1 in 25 explosions is shown on your screen without having happened: a rocket that seemed to hit someone who just dodged it. It does no damage, and the rocket's real explosion is still shown.

**Done when:** two machines on your LAN can fight for 10 minutes with no visible rubber-banding, wrong hits or disconnects.

## Phase 3.5: Public server (built)

A server on the VPS that's always on, so that players don't have to be on the same network. `deploy/README.md` has the setup.

- Desktop players join with `orbifrag join 72.62.114.183`, over plain UDP, exactly as on a LAN
- The browser version is at https://orbifrag.nyaaa.fun
- Two containers: the windowless game server, and nginx with the compressed page
- Up to 8 players. Whoever comes next is told that the match is full.
- Every push to `main` tests, builds and deploys, as for duke.nyaaa.fun

**Why the game doesn't go through nginx:** nginx's web proxy and the Cloudflare Tunnel only pass on web traffic, such as WebSocket. That resends every lost message in order, so everything behind it waits. With UDP, what got lost is skipped or already repeated in the next message, and the rollback from Phase 3 corrects the rest.

**Known and left for later:**

- Anyone who knows the address can join. There are no accounts, names or passwords.
- There is one match, which never ends (Phase 4) and starts over with every deploy.
- Everyone needs the same version of the game as the server.

**Done when:** you and a friend on another network play each other on it.

## Phase 3.6: Separate client and server (built)

The server and the client are separate programs that share a core. Each has its own folder.

| Part | What's in it | Depends on |
|---|---|---|
| `core` | The simulation, the settings, what machines tell each other, and the rules for whoever hosts | Nothing that draws, or reads a keyboard |
| `server` | Starts a match without a window, loads `server.toml`, listens for players | `core` |
| `client` | Window, graphics, HUD, keyboard and mouse, joining, the browser page | `core` |

- Neither the client nor the server may use the other. The compiler enforces it, because they are separate packages.
- Playing alone and hosting from your own window stay part of the client. Both need someone to decide hits and deaths, which is why the rules for hosting belong in `core` and not in `server`.
- The server has none of the engine's graphics. `cargo tree -p orbifrag-server` lists everything that's in it.
- The physics and networking options are only set in `core/Cargo.toml`. With different ones, the client and the server could simulate differently.
- The tests that join several machines together are in `client`, because it's the only part that can join. The server in them is the same one that `orbifrag-server` starts.

**Done when:** everything works as before, with the same tests passing, and the server builds without any graphics code.

## Phase 3.7: Browsers join the match (built, needs a deploy)

So that friends can playtest by opening a link: https://orbifrag.nyaaa.fun, then **Play online**.

- Browsers can't use plain UDP. They use WebTransport, which runs over UDP and also skips lost messages. Desktop players keep using plain UDP, in the same match.
- It needs a second UDP port on the VPS (5889), and a certificate, which the server makes and renews by itself. `core/src/browsers.rs` explains how.
- Only `orbifrag-server` lets browsers in, because they also need a website that tells them how to join. `orbifrag host` is for desktop players.
- Tried with Chrome and Firefox

**Known and left for Phase 6, which fixed it:** browsers stop the game in a hidden tab, so whoever looks away for more than a few seconds is out of the match and has to reload the page.

**Done when:** a friend opens the link and plays against someone on the desktop version.

## Phase 4: Match rules (built)

The question it answers: do lives and a clock make each fight matter? Not in it: teams, names, lobbies and voting.

**How a match goes**

1. Waiting: with fewer than two players, you can move, shoot and respawn freely. Nothing counts.
2. Countdown: 5 seconds, still warming up.
3. Playing: everyone starts in a place of their own, with 20 lives, for at most 10 minutes. At 0 lives you're out, and you watch the others.
4. Results: 12 seconds in which nobody can hurt each other. Then the next match begins by itself.

**Rules**

- The last one standing wins. When time is up, it's whoever has the most lives, then the most kills. If those are equal too, it's a draw.
- Getting lost in space counts as a kill for the last player who hit you, unless you landed in between. It costs a life either way, and so does blowing yourself up.
- You come back at the starting place furthest from everyone else.
- Whoever joins during a match gets as many lives as the player with the fewest, so they can play right away without an advantage. Someone who is out could leave and join again to get back in; among friends that's fine.
- `lives`, `match_minutes`, `countdown` and `results_delay` are settings of the server, like the rest. 0 lives means fighting without an end, and 0 minutes means no time limit. Practising alone never ends.

**How it works**

- The host announces when the countdown ends as a tick, ahead of time. So everyone starts on the same tick, without waiting for a message (`rules.rs`).
- Starting, leaving and joining matches all happen in one running game (`play.rs`). Leaving tells the others at once, so your place is free right away.

**Menu**

- Starting the game without anything after its name opens the menu: join, host, practise, settings, quit. `orbifrag host` and `orbifrag join` still go straight into a match, and `orbifrag practice` is what starting without anything used to do.
- Esc shows the menu during a match, next to the debug menu. Everyone sees the server's settings there, but only the host can change them.
- In a browser, the page is the main menu at first. After that, the game has its own (since Phase 6).
- Settings are each player's own, and are remembered: on Linux in `~/.config/orbifrag/settings.toml`, in a browser in its storage. Mouse sensitivity, roll speed, field of view, fullscreen, resolution, frame rate cap. Browsers have sharpness instead of the last three, which helps slow computers.
- Window managers that tile, such as i3, decide the size of windows themselves. There the resolution only matters in fullscreen.

**Tests:** pull requests to `main` now run the tests before merging, except the ones that play over a network. Those need a machine to themselves, so they only run while developing.

**Done when:** a full match runs from menu to results to rematch without restarting the game, and your settings are still there the next time you start it.

## Phase 5: Playtest and finish the MVP (built, needs a playtest)

The question it answers: does a group that finishes a match want another? Not in it: music, an announcer, new weapons and new maps. `PLAN.md` has ideas for those.

**Sound**

- The game makes all its sounds itself when it starts, out of noise and simple waves (`synth.rs`). So there are no files to ship, and changing a sound means changing a number. `cargo test -p orbifrag write_them -- --ignored` writes them to `target/sounds`, to listen to them outside the game.
- They're a bit crunchy on purpose.
- Shots, explosions and deaths come from where they happen, and far away only the rumble is left. You can hear a rocket coming.
- A hit on someone else ticks, lower for more damage. A kill goes up at the end.
- Boots, landings and hops only make a sound for yourself. The faster you fly, the louder the rush.
- Beeps for the last 3 seconds before a match, and signals for its start and end.
- Volume is in the settings menu.

**Downloads**

- Every deploy also makes the desktop version for Windows and Linux and puts it on GitHub, under one release that's always the newest. The page links to it. So what people download always matches the public server.
- To make them here: `docker build --target windows --output target/downloads .`, or `linux`.
- Windows warns about the game, because it isn't signed. Signing costs money every year, so that waits until strangers play.

**Health**

- Two new server settings, both 0 until a playtest says otherwise: `health_recovery` (how much comes back each second) and `health_for_kill`.

**The playtest**

1. The host can change every setting while everyone plays. Change one thing at a time, and play a whole match before judging it.
2. After each match, the host's log has a line for each player: boot use, speed, and shots, damage and kills for each weapon. On the public server that's `docker logs`.
3. Watch without helping. What people don't understand in their first minute is what the game has to explain better.

What to look for, and what to try first:

| If you see | Then |
|---|---|
| Someone never turns the boots off | They don't know why they should. Is being in the air worth it? |
| Almost all kills come from one weapon | Look at what the other one is for before changing its damage |
| Nobody rocket jumps, or only once per life | It costs too much: try `health_for_kill` 50, or `health_recovery` 2 |
| Fights stop because people lose each other | The arena is too big for that many players, or rockets are too slow |
| Matches always run out of time | Fewer `lives` |
| Many deaths in space that feel unfair | `arena_radius`, or a warning before the edge |

Ask everyone the same: When did you feel in control? When did you die without knowing why? What did you want to do but couldn't? Another match?

**Done when:** a group finishes a match and wants another.

## Phase 6: Better online play (built, needs a match on the real server)

Phase 3.7 made it possible to play in a browser. This makes it good. Nothing here blocks the MVP.

**Looking away and coming back**

- In a hidden tab, the game keeps going for two minutes, without drawing anything. After that, the server lets the player go, so that a forgotten tab doesn't take up a place.
- "Try again", "Leave" and "Play online" work without loading the page again. If the server was updated in the meantime, the page loads itself again, because an old page can't join a new server.

**Speed**

- Every call from the browser into the game ran all of Bevy's start-up code again, thousands of times per second. `client/web/build.sh` explains why, and turns it off. In a full match with a processor slowed down 4 times, that took the frame rate from 23 to 42.
- The simulation was never the problem: it takes about 2% of the time on a fast computer, even with 8 players fighting. What's left is Bevy's drawing. "Sharpness" in the settings helps if the graphics card is the slow part.

**Download**

- 7.8 MB instead of 12.5 MB, with Brotli compression.

**Browsers**

| Browser | Works? |
|---|---|
| Chrome | Yes, tested |
| Edge, Brave, Opera | Should, they use the same engine as Chrome |
| Firefox | Yes, tested |
| Safari | Unknown. It needs WebTransport with a certificate that the server made itself. Someone with a Mac has to try |
| Phones | No, there are no touch controls |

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
| 4 | How many lives, and who wins at 10 minutes? | Decided: 20 lives. Last one standing wins; on time, most lives left, then most kills. Both are settings. | Phase 4 |
| 5 | How many players? | Design for 2 to 8 | Phase 3 |
| 6 | Does health come back during a life? | No, for now. Slow recovery and health for kills are both server settings to try in a playtest. Without either, every rocket jump costs you for good. | Phase 5 |
