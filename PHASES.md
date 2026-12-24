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
- With VSync on, the cap stays just below the screen's refresh rate, as otherwise finished frames queue up and the mouse lags. Every frame is handed over for drawing at an even pace, and begins only as early as the game's work needs, so that it sees the newest mouse movement (`client/src/pacing.rs`).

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
| 5 s of firing in open space | 21 m/s (nothing since it lost its recoil) | 54 m/s |
| Jumping off the ground with it | 19 m up (16 since it lost its recoil), costs 25 health | 6 m up, free |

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

1. Waiting: with fewer than two players, you can move, shoot and respawn freely. Nothing counts. Someone who closed the game or reloaded the page doesn't count as a second player, although the server only drops them after five seconds.
2. Countdown: 5 seconds, still warming up.
3. Playing: everyone starts in a place of their own, with 20 lives, for at most 10 minutes. At 0 lives you're out, and you watch the others.
4. Results: 12 seconds in which nobody can hurt each other. Then the next match begins by itself.

**Rules**

- The match is over when only one is left, or when time is up. Whoever has the most points wins, also if they're out by then ([Points](#points-built-needs-a-playtest)). Until 23 December 2026 the last one standing won, and lives came first, which was boring: hiding won. For a day after that, it was the most kills.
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
- Settings are each player's own, and are remembered: on Linux in `~/.config/orbifrag/settings.toml`, in a browser in its storage. Mouse sensitivity, roll speed, field of view, fullscreen, resolution, VSync, frame rate cap. Browsers have sharpness instead of the last four, which helps slow computers.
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
- Your boots only make a sound for yourself.
- Beeps for the last 3 seconds before a match, and signals for its start and end.
- Volume is in the settings menu.

**Sound design** (built, needs ears: so far it has only been measured)

The question it answers: can you play better with your eyes on one enemy, because you hear the rest? It should feel dangerous and clear, not busy. Not in it: music, an announcer, and a slider for each kind of sound. That one comes with the music.

What matters most, first:

1. Danger. Others' guns are louder than yours, and loudest if they aim at you. A rocket gets louder the closer it's going to pass, higher as it comes, and lower once it's past. When you're hit, you hear from which side, and deeper the less health you have. An alarm sounds once below 35 health.
2. Results: hits, kills and your own death. While they or a hit on you sound, everything else gets quieter for a moment.
3. Your own body. Boots power up and down. They hum louder and higher the faster you fall and the closer the ground is, and end in a clunk that tells how hard you landed. Standing is silent, and so is flying fast.
4. Your equipment. Switching weapons, the moment one is ready, a dry click if it can't shoot yet, and a quiet note when the jump pak has another burst.

- The three guns differ in pitch and rhythm, even far away: a deep hollow thump, a wide crack with a pump after it, and dry metal.
- Asteroids and structures muffle what's behind them, and what's behind you is a little duller.
- You hear others land and jump, but only from close by.
- All of it is mixed into one sound that never gets louder than a sound card can play (`voice.rs`). With more than 32 at once, the faintest goes.
- `cargo test -p orbifrag write_ -- --ignored` also writes a duel, a landing and a crowd to `target/sounds`, as you'd hear them in the game (`sound_scenes.rs`).

**Downloads**

- Every deploy also makes the desktop version for Windows and Linux and puts it on GitHub, under one release that's always the newest. The page links to it. So what people download always matches the public server.
- To make them here: `docker build --target windows --output target/downloads .`, or `linux`.
- Windows warns about the game, because it isn't signed. Signing costs money every year, so that waits until strangers play.

**Health**

- Two new server settings, both 0 until a playtest says otherwise: `health_recovery` (how much comes back each second) and `health_for_kill`. After the first playtests with bots, a kill gives 50.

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

## Phases 7 to 12: fun with two to four players

| | |
|---|---|
| **Question** | Do two friends want a rematch, again and again? |
| **Players** | 1v1 first, 4 at most. Anything that's only fun with 8 can wait |
| **Feeling** | "I got there because I fly well, and I hit them because I saw where they were going" |
| **Scope** | One map done really well, and the ways to move and fight in it |
| **Not in it** | Teams, match types, server browser, lobbies, trained AI, music, announcer, player animation, laser, melee, insides of asteroids. They stay in `IDEAS.md` |

How every phase here goes:

1. Build the smallest version, with its numbers in the tuning panel.
2. You try it, alone and then with a friend. I can check that it works and stays in sync, but not whether it's fun.
3. Keep it, change it or throw it out, before the next phase starts. Throwing something out is a good result: a few strong parts beat many weak ones.

Every phase changes what machines tell each other, so each deploy means a new download for desktop players. Browser players get it by themselves.

## Phase 7: Jump pak (done)

**The question:** is it more fun to change course in the air with a burst than only with guns?

- One key (Shift) gives a short, strong push the way your movement keys point, or where you look if you press none. It's a burst, not flying.
- It works with the boots on and off. With the boots off, it's the first way to steer that doesn't cost a shot.
- It has two charges, which come back over time. The HUD shows them, and others can see and hear your burst.
- Settings: push, length, charges, time to refill. 0 charges turns it off.
- The log after each match also says how often each player used it, as it does for the boots.

**What to try:** cross from one asteroid to the next. Dodge a rocket in the open. Then do the same with the pak turned off. Do you miss it? Do you still rocket jump?

**Done when:** you miss it when it's off, and rocket jumps are still worth their health.

**First numbers:** a burst gives 10 m/s over 0.2 s, and each of the two charges takes 4 s to come back. Straight up, a jump reaches 1.2 m, with one burst 5.3 m, with both 13 m, and a rocket jump 19 m. With 12 m/s, both bursts went as high as the rocket, for free.

**Good to know:**

- Each burst takes a new press. Holding the key does nothing more. A second press during a burst waits for its end.
- The direction is fixed when you press, so you can look elsewhere during the burst.
- On the ground, a burst goes along it even if you look down a little, and friction waits until it's over.

**One charge, from 21 December:** with two charges back every 4 s, the pak was the fastest way everywhere, and rocket jumps and recoil an afterthought. Now there's one, and it takes 8 s. The question is whether people spend more time on structures, and move with their weapons.

**Verdict:** it stays. Steering in open space is the best part. Two ideas for later are in `IDEAS.md`: the second charge as a pickup, and bursts straight up and down.

## Phase 8: Grapple to asteroids (done)

**The question:** does it add something that the boots, guns and pak don't?

- Hold a key to hook onto what you aim at, up to a maximum distance. The rope doesn't reel you in: it swings you around the hook, and you keep your speed when you let go. Swinging around an asteroid to turn at full speed should be the best use of it.
- It hooks onto asteroids and, from Phase 10, structures. Not onto players.
- Others see the rope, so a grappling player is easier to predict and hit.
- Settings: range, time before the next one. A range of 0 turns it off.

**What to try:** turn sharply around an asteroid without losing speed. Save yourself from drifting off. Chase someone.

**Done when:** you can name a moment where only the grapple would do. If you can't, it goes, or it replaces the pak.

**How it works**

- Hold C or the middle mouse button. A ring around the crosshair shows when the hook would catch something. If you hold the key before that, it hooks on as soon as it can.
- It reaches 25 m, about half of most gaps between the asteroids.
- It never pulls. The first version reeled you in at 20 m/s and reached 45 m, and that was too much.
- The rope is loose while you get closer to the hook. At your closest point it gets its length, and keeps it. Then you go around in a circle at full speed. So hook close to your path for a sharp turn, and further away for a wide one.
- Passing 8 m from the big asteroid, hooking on to its closest point turns you 90 degrees before you land. The far edge turns you about 115.
- Getting even closer later makes the rope loose again, but not shorter. Always shortening it was the other idea, but then one burst towards the hook would leave you on a tiny circle.
- Hooking on to something behind you stops you.
- It can't make you faster, so it's no way to travel by itself.
- The boots wait while you're on the rope in the air. On the ground, they work as always.
- It lets go when you do, when you get to the hook, or when another asteroid gets in between. The next hook takes a second.
- The rope goes through players.

**Verdict:** it stays, without reeling. Still to judge while playing: whether stopping dead is too strong, and whether 25 m is enough.

## Phase 9: Weapons (done)

**The question:** does each weapon have its own moment?

| Weapon | Its moment | What it does to you |
|---|---|---|
| Rocket launcher | Hitting the ground next to someone, and launching yourself | A big jump, for health |
| Shotgun | Close, in passing | One hard kick |
| Revolver (a machine gun until 22 December) | Someone in the air, at medium range | A small push with each shot |

- First, rockets become general projectiles. Then both others are mostly numbers.
- The shotgun gets a setting for how fast its pellets fly. 0 is instant, as now. So you can compare both in one evening instead of deciding up front.
- The machine gun fires projectiles that you have to lead. It's weaker up close than the shotgun.
- The network has to stay calm with four people holding the trigger, so that's measured.

**How it works now**

- Key 3 is the revolver, since 22 December: 2 bullets a second, 20 damage each, and 6 in the cylinder. It took the place of the machine gun, which is retired for now, and kept its other numbers. The machine gun fired 7 times a second for 10 damage at first, then 3 times for 20 with 12 in the magazine. Commit `b69e62a` still has it.
- The revolver's bullets are like the machine gun's. They fly at 180 m/s (120 until 21 December) and end after 160 m. So at 30 m, you aim 3.3 m ahead of someone who drifts by at 20 m/s.
- `shotgun_speed` in `server.toml`, or in the debug menu while you play, is how fast its pellets fly. It's 180 now (120 until 21 December), like the bullets, and they end after 80 m. 0 is instant, up to 200 m.
- Key 4 is the sledgehammer, since 21 December. It does 2.5 damage for each m/s that you and the other pass each other at. A click swings it, which adds 10 m/s. Holding the button keeps it out in front of you after that, and then only your own speed counts, from 10 m/s on. One press is one hit, and it knocks them away at 1.2 times that speed. Walls stop it, but it doesn't bump into them: a hammer with a body of its own would be one more thing for every machine to guess and correct.
- Every weapon but the hammer has a magazine: 4 rockets, 2 shotgun shells or 6 bullets. Reloading takes 1.33 seconds for the revolver and 1 for the shotgun. Rockets go in one at a time, 1 second each, and you can shoot as soon as there's one in, which stops the loading. R starts it, and an empty weapon does it by itself. Holding the trigger on an empty launcher shoots every rocket as it goes in, so for a full salvo you have to let go and wait. Switching weapons cancels it, but rockets that are in stay in. So when you run dry, you choose between waiting and using something else. Both numbers are settings for each weapon, and a magazine of 0 never runs out.
- Switching weapons takes 0.5 seconds (`weapon_switch`; it was 1 at first, then 0.75) before you can shoot or reload. The gun comes up from below and is in place when it's ready. The first weapon in a new life is ready at once. So you pick your weapon before the fight, instead of following a rocket with the shotgun.
- While you reload, boxes above the crosshair show how far along it is: one for each rocket, or a single one for the whole magazine of the other weapons. The gun jerks and clicks with every rocket that goes in, a bit higher each time.
- Others hear it when you start to reload close to them, and more quietly every rocket after the first.
- So every gun is still an engine, but one with pauses. How much ammo you have in total is unlimited until there's something to pick up (Phase 10).

With perfect aim at someone who stays where they are, in damage per second:

| Distance | Shotgun | Revolver | Shotgun, with reloading | Revolver, with reloading |
|---|---|---|---|---|
| 2 m | 107 | 40 | 101 | 32 |
| 5 m | 107 | 40 | 101 | 32 |
| 10 m | 53 | 40 | 50 | 32 |
| 15 m | 36 | 40 | 34 | 32 |
| 30 m | 9 | 40 | 8 | 32 |

Rockets fly at 75 m/s since 22 December (50 before), so they're harder to dodge than they were. Direct hits with rockets do 113 a second from any distance, or 90 with reloading, but they're still the easiest to dodge.

| Holding the trigger, boots off | Speed after 2.7 seconds |
|---|---|
| Rocket launcher | 12 m/s |
| Revolver | 12 m/s |
| Shotgun | 27 m/s, in three kicks |

- With four people holding the trigger on a bad connection and shooting into open space, the first machine gun added 50 to 60 kB per second to what each one receives, which is about 7 while nobody does anything (45 before Phase 11). The shotgun hardly adds anything. The whole list of bullets is sent again whenever it changes, so a longer range costs more. If that ever becomes a problem: sending only the changes (`replicate_diff` and `predict_diff` in lightyear) brought it down to 1 to 12 in a test, even with unlimited range.
- When someone lets go of the trigger or switches weapons, the others may see one or two bullets more than were really fired. They never hurt anyone.

**What to try:** win a match with each weapon alone. Then see in the log which ones people really use.

**Done when:** nobody wins with only one weapon, and nobody asks what one is for.

## Phase 10: The map (first half built, needs a playtest)

**The question:** how much open space, and how much to hide behind?

**First, so that trying is cheap** (built)

- The map moves out of the code into a file, which the host sends to everyone. The host can change it while people play, like `server.toml`. Otherwise, everyone would need a new version for every idea.
- What now depends on the three asteroids has to come from the file: where you appear, where you look first, the middle of the arena and the practice dummies.

**Two more asteroids** (built)

- Both small, and inside the space we have instead of around it. With two players, a bigger arena mostly means looking for each other.
- The emptiest part is between the medium and the small asteroid, 93 m apart, while the other gaps are about 50 m. A first guess is one of 9 m radius at (30, 62, -20) and one of 11 m at (35, 20, -85). Then every asteroid has another one about 50 m away or closer, and no gap is below 30 m.

**Structures, in three steps** (built)

1. **Cover:** walls, pillars and arches on the surface. Down stays the middle of the asteroid.
2. **Things to stand on:** platforms, ramps and roofs. Now the game only counts you as standing when you're on the asteroid itself, so a roof would be like ice. It has to look at what's really under your feet.
3. **In between:** a few pieces that float in open space, as cover on the way and something to grapple. The boots don't pull towards them.

**How it turned out**

- The map is `map.toml`. Save it during a match, and everyone has the new map within a second. The menu shows where you're standing the way the file puts it, and what's wrong with the file if it has a mistake.
- All three versions are in that one file: everything says from which `cover` on it's there. That's a setting, so the host's slider switches between them while people play.
- On a curved surface, a straight ramp with a gentle slope never gets to the ground, which falls away faster than the ramp does. A `deck` is a platform with a ramp that always gets there.
- The horizon is cover too. On the big asteroid, two people standing on the ground lose sight of each other after about 20 m, so height is worth a lot: a roof shows you more, and shows you to more people.
- Walls stop blasts as well as shots.
- Floating pieces can't be exactly halfway between two asteroids, or down changes while you walk across them. A test checks it for our map.
- Boots as a slingshot: the drag that stops endless orbits used to slow you down on the way in, too. Now it only works on the way out. Falling past the big asteroid from 25 m/s gives 43 instead of 28, if you turn the boots off at the closest point.
- Places to look at first when you play: is the middle version (2) too crowded or too open, are the roofs too strong, and does anyone use the floating pieces?

**A reason to move**

- Health packs at a few places, which come back after a while. In a duel, whoever knows when they return decides where the next fight is. Without them, the best plan is to sit behind a wall. They're also the answer to try first for open decision 6.
  - **Built.** Six of them, in `map.toml`: one on each small asteroid and two on the big one, under arches and roofs where there are any. Each gives 50 health and is back after 30 s (`health_pack` and `health_pack_delay`). Nobody picks one up at full health, and they're all back when a match starts. A plate stays where one was, and everyone hears one being taken. Bots go for them when hurt, but only know that one is gone once they've been close enough to see.
- Ammo, in the same way. From then on, each weapon has a limited amount in total, not only in its magazine.

**Finding the balance**

- Three versions of the same map, from open to crowded, to play one after another.
- The log says how long it took until the first hit, how long people went without seeing each other, and where they died.
- If people lose each other, try less cover first. A marker for the direction of the nearest opponent comes second.

**Done when:** in a 1v1, you meet within seconds, you can get away but not hide, and every asteroid gets used.

## Phase 11: Networking (built, needs a playtest)

**The question:** what do we send that nobody needs, and can we run at 128 ticks a second?

Built:

- **Inputs go out once per tick.** Before, every frame sent them again, so one fast computer made more traffic for everyone.
- **What stayed the same stays home.** Positions and speeds were sent 64 times a second even when everyone stood still, because the simulation overwrites them with the same values. Someone who's wrong about a player who stays put gets corrected anyway, and a test checks it.
- **Inputs take 8 bytes instead of 31.** Your own machine rounds your aim the same way before using it, by at most 2 cm at 100 m, so that everyone works with exactly the same one.

What each of four players downloads and uploads while everyone runs, turns and shoots, in kB per second, with everything below:

| Everyone at | Before | Now |
|---|---|---|
| 60 fps | 56 down, 12 up | 27 down, 5 up |
| 144 fps | 101 down, 28 up | 29 down, 6 up |
| 240 fps | 146 down, 45 up | 29 down, 6 up |
| 60 fps, standing still | 33 down, 5 up | 9 down, 4 up |

General compression (LZ4) saved only 1 or 2 more on top of packed inputs. Tried again on 20 December, with packets bundled and lightyear's own LZ4 on every connection: at most 1% less, also with 36 bullets in flight. Most packets are under the 128 bytes where it starts, and the rest are numbers that don't repeat. Rounding positions would do more, and was done on 23 December (Phase 17).

After that:

- **Replays come out right.** When your computer replays the last ticks to correct something, it now also goes back to what the physics knew about who touches what. Before, replays while running ended up to 3 cm off.
- **Replays go back three quarters of a second** instead of a third. With 300 ms of ping, others used to be metres away from where they should be. Now they're in the right place, except for a few moments in the first second after joining.
- **Replays cost less,** because each tick runs on one thread. Handing out so little work took longer than doing it.
- **One packet 64 times a second,** instead of one for every little piece of news. That's 64 a second instead of about 160, and 5 kB per second less, plus what each packet costs on top.
- **The server sets the tick rate.** `tick_rate` in `server.toml` can be 64, 96 or 128. It's read when the server starts or someone opens a match, and everyone who joins goes along. However fast it ticks, messages still go out 64 times a second.
- **Every rate plays the same.** A test does the same things at all three, and nothing differs by more than 5%: running, jumping, the jump pak, how quickly guns fire and reload, and bunny hopping. The last one needed work: steering in the air happens 64 times a second at every rate, because otherwise 128 ticks would need another way of turning.

With four people running and shooting at 144 fps and 60 ms ping:

| Ticks a second | Download | Upload | Work for each frame |
|---|---|---|---|
| 64 | 29 kB/s | 6 kB/s | 0.6 ms |
| 96 | 34 kB/s | 8 kB/s | 0.7 ms |
| 128 | 37 kB/s | 9 kB/s | 0.8 ms |

All of this was measured on one fast computer, with players who have no window. **64 stays the default until 128 has been tried** in a browser, on a slow computer and on the real server.

**What to try:** play a few rounds at 64, then at 128, without telling the others which is which.

## Phase 12: Bots

**The question:** can you playtest a change without calling a friend?

- They're written by hand and press the same buttons as a player: no flying or aiming that you couldn't do.
- They move around with the boots, pak and grapple, lead their shots, take cover and fetch health.
- Three levels. They differ in reaction time, aim and how well they move, not in health or damage.
- `bots` in `server.toml` fills a match up to that many players. One leaves when a person joins. So a stranger who opens the page always has someone to play against.
- They can also play each other without a screen, much faster than real time. That finds crashes, places where they get stuck, weapons that win too often and parts of the map that nobody visits. It doesn't say what's fun.

**Done when:** the middle level beats you sometimes, and you can tell why.

`BOTS.md` has the research behind this. It's built in six steps:

1. **Done.** One bot over the network. It decides 0.2 s ahead and the host sends its keys to everyone, so most people never have to correct where they see it.
2. **Done.** Getting around. Eight times a second it tries out a few dozen moves with the rules as they are right now, and follows the best one. None of the moves are written down, so bots still know how to move after the settings or the map change.
3. **Done.** A fight: it sees and hears what a player could, its aim starts off target and settles, and it picks weapons by distance. One level only. "Add a bot" is in the menu when you practise alone or host, and the debug menu says what each bot is doing and why.
   - **After the playtest:** players are astronauts now, with the gun they hold and boots that glow while they're on. The glow grows with distance, so you can tell from the next asteroid. The trim and the glow are one paint per player, ready for team colours (the practice dummies wear them). Shots and blasts hit a box around the astronaut that turns with where they look, not the ball they roll on, so a shot just beside the shoulders misses now; the shotgun spread went from 6° to 5° so that it still wins up close. Health packs came too (Phase 10), and bots fetch them.
4. **Built, needs a playtest.** Three levels and a habit for each bot.
   - `bot_level` in `server.toml`: 1 easy, 2 middle, 3 hard. It's in the tuning panel too, and bots already playing change at once. They differ only in their heads: easy reacts in 0.45 s and aims 8° off at first, settling at 1.4°, never shoots rockets at your feet, and keeps fighting when hurt. Middle is the one from step 3. Hard reacts in 0.25 s, aims 3° off and settles at 0.5° in 0.7 s, and when hurt it's meant to get out of sight and reload there (the report doesn't measure that part). All three lead their shots: without it, easy hit 6% and won one fight in five.
   - Each bot that joins takes a habit that none of the others has, picked at random, and is named after it: the **Grudge Bot** goes for whoever killed it last, the **Brawler Bot** likes the shotgun and being close, the **Marksman Bot** the machine gun and keeping its distance, the **Careful Bot** heals early and backs off sooner, and the **Rocket Bot** likes rockets. A habit is only a different price on the same choices.
   - The report plays 15 more matches in which every level meets every habit equally often. Kills for each death: easy 0.41, middle 0.92, hard 1.80. Each habit shows in its own number: the Grudge Bot's kills are revenge half the time (others: a third), the Brawler gets 66% of its kills with the shotgun, the Marksman 65% with the machine gun at 19 m, the Careful one takes two thirds more health packs, and the Rocket Bot gets a third of its kills with rockets (others: a fifth).
   - Brawlers win most (1.32 kills a death) and Marksmen least (0.65), which says the same as the report on weapons: up close is strongest.
   - Not yet: a habit that grapples. Bots only swing on asteroids, not on structures, and hardly ever choose to.
   - **Done when** the middle level beats you sometimes, and you can tell why. Only a playtest says that.
5. **A first version.** Bots on the server: `bots` in `server.toml` (4 by default) fills any match others can join up to that many players while at least one person is there. A bot leaves when someone joins, one comes back when someone leaves, and they all go when nobody is left. Not measured on the VPS yet. `bot_mode` 1 keeps `bots` bots instead, who only make room when the server is full. Only `orbifrag-server` adds them by itself; whoever hosts from the menu adds them there.
6. **Done.** Bots against bots in fast-forward, as a report: `cargo test --release -p orbifrag-core bots_play_each_other -- --ignored --nocapture` plays four matches of four bots on each version of the map (`cover` 1 to 3), with `server.toml` as it is, and writes `target/reports/bots.md`. These bots are all of the middle level and without habits, so that a change to the map is all that changes. With the 15 matches for step 4, 239 minutes of play take about 75 s. The first report, on 20 December:
   - No crashes, nobody stuck (staying within 3 m for 8 s, which a test shows it notices), nobody lost in space.
   - The shotgun gets 44% of the kills, the machine gun and rockets about 28% each. Rockets kill at a median of 15 m, the shotgun at 9, the machine gun at 26.
   - Bots fight in the open: only 9 to 14% of their time is near a structure, and the version of the map hardly changes anything else. So bots can't tell us yet how much cover is right; that needs them to take cover, or people.
   - Half the deaths are on the big asteroid, most of them around the arch and health pack at [20, 100], and a quarter in between asteroids. The Boulder and the Medium asteroid get 3 to 10% of the time. That pack is taken 8 times a match, the Boulder's twice.
   - They hardly grapple (0.6 hooks a minute) and never rocket jump on purpose (they do now, see step 7). The pak, 15 bursts a minute.
   - With four, nobody has to look for anyone: someone is in view 85% of the time, and the first hit comes after 3 to 4 s.
7. **Built, needs a playtest.** Bots shoot to get somewhere, so that people see how it's done: a rocket at the ground, or the recoil of the shotgun, from the ground and in flight. Each is one more thing they try out in their heads, with its push and what it costs them.
   - Over 20 trips between asteroids: 125 s with neither, 105 with rockets, 96 with recoil, 94 with both. Thinking takes about as long as before.
   - After a rocket jump they want 45 health and armor left, and each point costs 0.04 s, so it has to win about a second. The Careful Bot wants 70 left and pays double, the Rocket Bot pays half. A shell costs 0.3 s. All levels do both.
   - In 19 matches: 2.9 rocket jumps a minute for four bots, up from 0.1 by accident, and none killed itself with one.
   - Outside a fight they take the gun they need in hand. In a fight they only use the one they hold.

## Phase 13: Music (built, needs a listen in a match)

The question it answers: does the music make a fight feel bigger without covering what you need to hear? Space metal: an empty drone in the background, and breakcore and DOOM-style guitars in front.

- **Made while it plays**, like the sounds, so there's nothing to download (`client/src/music.rs`). The parts are written bar by bar like LilyPond (`client/src/notation.rs`), with time signatures that can change.
- **It follows the fight** (`client/src/soundtrack.rs`). Someone in sight builds it up, and being shot at and hitting heats it, which cools off over seconds. A fight on its own tops out below the peak: it takes kill after kill, or the last minute, to get there, and then it stays at least 20 s. Low health in a fight has a sound of its own on top, at any moment: a heartbeat on the beat, ringing ears, and the rest as if through a helmet. Takes cross-fade, over a second in and two out. Since 21 December; bots against bots showed the old way switching 64 times in two matches. Calm in the menu; it builds up through the countdown, and sounds muffled while you're dead.
- **Three takes as states**, all in A at related tempos: the map's own while it's calm (Drift, after Sewerslvt, 174), Forge in a fight (DOOM-style guitars in drop A, 116: two of its beats are three of Drift's), and Frenzy at the peak (after Machine Girl, 174). Within each, five tiers add parts on bar lines. It goes up at the next bar line with a cymbal swelling into it, and down only where a phrase ends.
- **Mixed under everything**: out of the way of the news like the world, and a little out of the world's way. A Music slider next to Volume.
- **Not in it yet:** a take per map (one map, so a constant), and checking the cost in browsers, where the sound is made on the page's own thread. Natively it costs about 1% of a core, and 20–30 ms to get ready at the start.

## Phase 14: HUD (built, needs a look)

- Health as a number and a bar at the top, under the clock. What you just lost stays light for half a second, then drains. Below 35 it turns red and pulses.
- Lives and kills next to it, speed and the boots at the bottom left, the weapon, ammo and switching at the bottom right.
- A red arc around the crosshair for each hit, pointing where it came from, for a second and a half.
- Where the boots pull: a diamond on the spot, with how far it is, or at the edge of a ring around the crosshair when it's off screen. Faint while the boots are off, gone while you stand.
- A red X on the crosshair for a kill.
- F3 shows the asteroid you're over and how high.
- **Later:** a screen when you die, with who did it and how.

## Phase 15: Chat (built, needs a try with friends)

- Enter or T opens a line at the bottom, Enter sends it, Esc closes it without leaving the game; in a browser, which always lets go of the mouse on Esc, it brings up the menu too. While it's open, the keys type instead of play.
- Lines show in the top right, above the kill feed, for 10 seconds, at most 5. While you type, the last 10 stay.
- The host passes each line on with the name it knows the sender by, never one from the message, and writes it to its log. Up to 120 characters, on one line, with only what the font has (plain ASCII). Four lines at once, then one every 2 seconds; whoever says more is told, once, and nobody else sees it.
- `/mute NAME` hides someone's lines on your machine, `/unmute NAME` shows them again. Since 24 December 2026 there's also `/rtv`, `/1` to `/9` for voting, and `/help`. What your machine doesn't know goes to the host, who answers only you.
- Bots don't talk.

## Phase 16: Server commands (built, needs a try on the VPS)

- `docker compose exec server orbifrag-server command status`, or `console` for several. The commands go through a socket file in the server's folder that only its user can use, so whoever can log in to the VPS is the admin and nothing needs a password. A server started in a terminal also reads commands typed there.
- `status`, `kick NAME`, `restart`, `map`, `say TEXT`, `settings`, and any setting by name: `bots` shows it, `bots 2` changes it until the server restarts. `tick_rate` only counts at the start. `SERVER.md` has the list.
- A kicked player's game leaves and says why, and the others see it in the chat. The server removes their player at once, so a changed game that doesn't leave can only watch. They can join again: no ban yet.
- `restart` ends the match like time running out, but without results: scores reset, whoever was out plays again, and the countdown starts once there are enough players.
- Every command and answer goes to the log. The same commands can come from the chat later (33), once there's a safe way to tell who's an admin.

## Phase 17: Speed (done)

Measured on 21 December 2026 with `cargo fps`: a bot plays in your place, uncapped, in a 1260x2074 window, on an i9 with 32 threads and an RTX A4500. Mailbox isn't offered there, so it draws with Immediate. `README.md` has the commands.

| | Before | After |
|---|---|---|
| Joined to a server with 7 bots | 420 to 530 fps, p99 frame 4 to 6 ms | 965 to 980 fps, p99 1.5 ms |
| Hosting 7 bots | 341 fps, p99 15 ms | 880 to 895 fps, p99 3.5 ms |
| Server with nobody there | 16% of a core | 4% |
| Server with 7 bots and 1 person | 17% of a core | 12% |
| Bots thinking, a tick of 8 bots without a window | 1.63 ms | 1.39 ms |

- Almost all of the game's gain: Bevy gave 24 threads to the game's systems, and waking them in every frame took longer than the work. The game used 4 from then on, which only changes anything on computers with 10 or more threads. 3 or 4 was best, 1 and more than 6 slower.
- The server runs its systems one after the other, without the bookkeeping for running several at once that it never did anyway.
- Bots do exactly what they did, as the fingerprint of their keys shows: asking which asteroid pulls normalizes only the nearest one's direction, and looking ahead checks the balls around structures before the structures.
- A bot that makes a plan takes about 1.5 ms at full speed. That was what remained of a host's slow frames, until bots planned in the background (below).

Again on 23 December 2026, at a cap of 60, in a small window drawn by the processor. `cargo fps` now keeps the processor awake like a game that's being played, also in a window without focus: at rest it's several times slower, and numbers from then say little about playing.

| | Before | After |
|---|---|---|
| Hosting 7 bots, the game's part of a frame | 2.5 ms, p99 5.8 ms | 0.9 ms, p99 1.2 ms |
| Joined to a server with 7 bots, the same | 1.3 ms, p99 1.8 ms | 1.3 ms, p99 1.8 ms |
| Joined, all threads together | 120% of a core | 103% |
| Joined, how often threads wake up | 43,000 times a second | 3,000 |
| Joined, download | 42 kB/s | 30 kB/s |
| Server, how long a tick with 8 bots keeps it, in real time | 7.0 ms, p99 12.5 ms | 0.8 ms, p99 1.4 ms |
| Server with 7 bots and 1 person, all threads together | 12% of a core | 11% |

- Bots make their plans on another thread (`core/src/later.rs`), and each plan begins two ticks after they start on it. Whoever needs a plan that isn't ready waits for it or makes it, so bots do the same on every computer, however busy it is. It's the same work, only not all at once, so it doesn't help a computer with a single core. They get around as fast as before, and won 977 of 1152 duels instead of 967.
- The game runs its systems one after the other, like the server and browsers, and has 1 thread for sharing out big lists instead of 4 (`client/src/threads.rs`). Most systems take less than 0.01 ms, and Bevy woke up threads about 40,000 times a second to share them out. Drawing still has a thread of its own. Hosting 7 bots on a real screen, at 4K and 60 fps, the game's part of a frame went from 2.4 ms (p99 7.8) to 1.1 ms (p99 2.1), together with the bots' plans. Not tried yet: a real graphics card without a cap, where 1 thread was slower than 4 on 21 December, before the systems ran in order. `ORBIFRAG_AT_ONCE=1 ORBIFRAG_THREADS=4 cargo fps` is the old way.
- Everyone hears of each key of a bot three times instead of five. There are no more replays than before, with 3% of messages lost at random; losing several in a row wasn't tried.
- Places are rounded to 1/2048 m, speeds to 1/8192 m/s, and turns to less than a hundredth of a degree, on every machine at the end of every tick (`core/src/rounded.rs`). So they take 24 bytes instead of 40 for each player, and what arrives is still exactly what the host has. After 10 seconds of drifting, someone is typically 1.3 cm from where they'd be without rounding; starting 1 cm/s faster makes 4.9 cm. Rounding only what's sent was tried first: small differences grew to 9 mm, with twice as many replays. In 30 matches with and 30 without, rounding took 29.6 kB/s instead of 34.2, with as many replays (2.2 and 2.1 in 6 seconds). This changed `PROTOCOL` to `..001a`, so older desktop versions have to update.
- Left: the arithmetic of looking ahead has no slow part that stands out.

## Phase 18: Polish before announcing it (built, needs a look)

- ORBIFRAG in neon tubes, with a black hole for the O: its disk turns, and specks of light spiral in. `client/src/logo.rs` draws it with egui above the menu, as wide as the menu during a match.
- The web page shows the same shapes as `web/logo.svg`, which the browser animates by itself, also while the game loads. `web/icon.svg` is the tab's icon. Tests write both from `logo.rs` (`ORBIFRAG_WRITE_LOGO=1 cargo test -p orbifrag logo`) and fail when they're out of date.
- The page has a line about the game, and link previews show `web/preview.png`, which `client/preview/make.sh` draws from the logo in headless Chrome.
- The start page has a button that downloads the desktop game for this computer: Windows and Linux get their file, others the release page.
- While the game downloads, a bar under the logo shows how much has come, against the unpacked size that `build.sh` writes to `pkg/size.txt`. The game takes the loading screen away after its third frame.
- Fullscreen in browsers: the game used to keep F11 from the browser. Now the browser's own fullscreen works, and the browser's settings have a switch for the page's fullscreen, where Chrome keeps Esc for the game's menu. On desktop, F11 switches fullscreen too.
- Death screen: who got you and with what, the health they have left, when you're back and how many lives you have left.
- Keys can be changed: Settings, then Keys (or "Change the keys" under the list in the pause menu). Two keys or mouse buttons for each action, kept by name with the other settings. A key can do several things; the keys screen shows those in orange and says what else they do. Esc, F11 and F3 stay where they are.
- Comfort, against motion sickness: on at first, V or the settings switch it off (`client/src/comfort.rs`). Lines at the sides that never move, dark edges while rolling or spinning fast, and turning upright slowly or with one cut when the boots find ground. At first the visor is on, the edges go 30% dark, and turning upright is quick, as without comfort. There was never any shaking, bobbing or blur. Nobody who gets sick has tried it yet.
- The menu's list of rooms has a box of a fixed size, also before the list arrives. It used to push the buttons down just as you clicked them.
- The scoreboard on Tab is a table: place, name, lives and kills, who is dead or out, your own line marked, and how the match stands.
- Browser input checked in headless Chrome: four keys held at once, all three mouse buttons held together, and keys let go when the page loses focus all reach the game. Nothing found to fix there yet.
- egui blends faint colours darker than a browser does, so the game makes the glow stronger. That was tuned on a software renderer.

## Items

**The question:** do things to pick up bring people to certain parts of the map?

- Armor takes damage in place of health, all of it, until it's used up or you die. A pack gives 25, up to 50, and is back after 30 s. Your own rockets use it up too, so armor also pays for rocket jumps.
- Armor packs lie on top of things: two roofs, and the pillar on the pebble.
- Two upgrades for the jump pak, one of each: a second charge, on the arch on the big asteroid, and a refill in 4 s instead of 8, on the arch on the small one. Both arches have a health pack under them. They come 5 minutes into a match and every 2.5 minutes after that. What nobody took stays, so there's never more than one of each. You lose them when you die, so whoever is ahead doesn't stay ahead for free.
- Everyone hears and reads when one appears or is taken, and a beam of light shows where it is.
- They first hovered over the platforms between the asteroids, but bots hardly ever hit them there, and it would have been fiddly for people too.
- In practice and in matches without an end, the upgrades are there from the start.

## Rocket launcher: back blast (built, needs a playtest)

- It has no recoil any more. What would push you back goes out of the back, as fire and smoke, and hurts whoever is right behind: up to 40 damage, down to nothing at 4 m, in a narrow cone. Never you, not even with your back to a wall. `rocket_backblast` and `rocket_backblast_reach` in `server.toml`.
- Rocket jumps are a little lower for it, 16 m instead of 19, because the recoil used to help. `rocket_knockback` makes up for it, but also throws others further.
- In 44 minutes of bot matches it never hit anyone: bots are hardly ever that close behind someone. So how it feels is for people to find out.

## Time trial (built, needs a playtest)

**The question:** is moving around the first map fun on its own, against a clock?

- Six checkpoints: one on each of the five asteroids, and a second on the arch on the far side of the big one. In any order, so finding the best route is part of it. The clock starts with your first move. B starts again, and so does dying.
- One in open space, between the asteroids, was tried and dropped: only 28 of 240 runs by bots got all of them. Without it, 160 of 160 did.
- Always the built-in map and settings, so that times can be compared. Weapons and items work as usual, so rocket jumps count.
- The ghost is a run that was really played, by one of five bots (27 to 53 s) or by you. It's whoever is just ahead of your best time. You hear its boots and its jump pak from where it is, to learn when to use yours.
- The slowest two bots only run, jump and use the pak and the grapple. The other three also rocket jump and use the shotgun's recoil, 6 to 8 shots each. You see and hear every shot. None of them goes for the jump pak's upgrades.
- Runs belong to a course: the map and the settings for movement. When either changes, your old times don't count any more, and the bots have to run again. A test says so, and `core/src/bots/course.rs` how.
- Later: times of other people. For that a server would have to check a run, not just believe it.

## Map vote (built, needs a playtest)

**The question:** does a new map after each match keep people for another one?

- While the results show (12 s), the number keys vote for the next map. Most votes win, a tie is drawn, and without votes the next one in the list comes. Bots don't vote.
- Weapons don't change in the meantime, as they're on the same keys.
- The new map comes when the results end. Everyone moves to a starting place on it and warms up until the countdown is over, which also names the map.
- On screen you're there at once. Mistakes of up to 10 m are still smoothed over; further than that, everyone would fly across the map for two seconds.
- Bots play a minute on each map in a test: 6 to 11 kills, and nobody gets lost in space.
- **During a match**, half of the people can ask for a vote with `/rtv`, and more than half have to want another map. A box at the bottom says how to vote, and goes once you have. More in [MAPS.md](MAPS.md#the-vote).

## Rooms (built, not on the real server yet)

**The question:** does one link get a friend into your match within a minute? [ROOMS.md](ROOMS.md) has the plan.

- A server with a website opens another match when the others are full, and closes it when it's been empty for a while.
- "Play online" finds the room with the most people. The page lists all rooms, and one click joins any of them.
- While you play in the browser, the address is the link to your room. "Copy invite link" in the pause menu gives it too.
- The desktop game has the same list, and takes a link in its address box or after `orbifrag join`. On Windows and Linux, a button on the page opens it with a click. Macs come next.

## Recording matches (built, needs people)

**The question:** where do people really go, fight and die, and what do they never use?

- A server with `record_matches = 1` writes one file per match with people in it. No names or chat, and everyone who joins is told.
- `tools/matches.html` draws them over the map: time spent, deaths, shots, and one match played back. It starts with people only; bots are one click away.
- Bots fight differently from people, so deaths can be filtered by who killed whom.

## Trails and star streaks (built, needs a look in a match)

**The question:** can you tell from far away where someone is going, and how they got there?

- Whoever flies faster than 12 m/s leaves a ribbon of light in the colour of their suit's trim. Each point stays 0.8 seconds, so faster means longer. Walking leaves none, so going slowly hides you.
- You don't see your own. The time trial's ghost has one, which also shows the way.
- Above 30 m/s, stars stretch away from where you fly to. The comfort settings keep them still, and those are on at first, so press V to see it.
- The numbers are sliders in the tuning panel for now, for whoever hosts, and aren't saved. If they matter for fairness they have to become settings of the server, which changes `PROTOCOL`.
- **Doubt:** it may be too easy to find people, and too hard to get away.
- **Later:** brighter where someone gained speed, from a blast, the pak or a kick, so that you can learn from how others move.

## Maps in files (built, needs a try)

Anyone can add maps without a new version of the game ([maps/README.md](maps/README.md), `core/src/maps.rs`).

- Every `.toml` file in `settings/maps/` is a map, with a title and an author if it says so. The game's own are still built in, and a file with the same name takes the place of one.
- Only the host needs the files. The vote says what the maps are called, so it works with any map, in browsers too. This changed `PROTOCOL` to `..001b`, and new maps don't change it any more.
- `maps` in `server.toml` picks which ones are in the vote, and their order. With more than nine, each vote is about the next nine, as there are nine number keys.
- A mistake leaves out only that map, and says which file and line.
- **No compression.** Maps are 4 to 12 kB as text, and 1.5 to 3.8 kB when they're sent, once for each map. bz2 would make them 0.6 to 1.3 kB, and what zip uses 0.6 to 1.5 kB, but then nobody could just open one. If maps ever have textures or sounds of their own, zip is the way, like Quake 3's `.pk3`.
- **Later, if wanted:** a button to save the map of the server you're on.

## A map for duels (built, needs a try)

Three were designed, and bots played 800 matches one against one, also on two older maps: [MAPS.md](MAPS.md#duels). **Perigee** came first and is in the
game. Spindle and Hourglass were close behind, and are in `maps/` to try.

- The tournament can be played again with any map: `core/src/bots/duels.rs`.
- A map file can say for how many it is (`players = 2`). Bots make room until there are only that many, and a duel isn't in the vote when more than two people are there. This, the vote by chat and the points changed `PROTOCOL` to `..001c`.
- **Found on the way:** bots drift in plain sight during fights, where they're easy to hit. With a price on that
  (`Tricks::drifting`), a bot gets 61% of the kills against today's (6 matches). It's 0 in the game for now.

## Points (built, needs a playtest)

**The question:** does everyone have a reason to fight, and one to stay alive?

- A kill is 100 points. Each one since you last died adds 25 to the next: 100, 125, 150 and so on, without a limit. Any death ends that, also your own rocket and space.
- Each life you have left is worth half a kill, 50 points. So everyone begins with 1000, and the number on screen is always how you really stand.
- The most points win, then the most kills. Hiding for a whole match leaves you at those 1000. Two deaths for each kill come to the same, but then the kills decide.
- On screen: points and lives at the top, what each kill brought, and who has three or more in a row on the scoreboard.
- `life_points` and `streak_points` are settings.
- **What bots say** (60 matches between equal bots, each counted again with other numbers): streaks make 14% of all points and lives 5%, and in 7% of the matches
  someone else won than by kills alone. The first numbers, 10 for a streak and 25 for a life, did so in 2%. Ten kills in a row, which would bring 2125 points instead of 1000,
  didn't happen once, and five or more in 1 of 67 lives. If someone much better than the rest runs away with it, a limit is worth another look. To count again: `core/src/bots/points.rs`.

**Ideas for more**, not built:

- **A price on the leader:** whoever ends a streak gets 25 for each kill in it. It would help whoever is behind, and make someone with a streak a target.
- **Style:** a little more for a kill in flight, or for knocking someone into space. It would reward what only this game has, but bots and people would have to be told apart from luck.
- **Assists:** half a kill for whoever did most of the damage, if someone else took the kill. Only matters with three or more.

## After that

Play with friends and the first strangers, using the playtest guide in Phase 5. `IDEAS.md` has everything else, with how difficult it is.

Next: rooms with invite links ([ROOMS.md](ROOMS.md)). For playing with strangers: commands in the game for admins (33 in `IDEAS.md`), or a vote to remove someone. Already built: names chosen on the start screen (a second "Ana" becomes "Ana 2"), chat, commands from the server's machine, a kill feed in the top right, and settings from outside the image (`SERVER.md`).

## Decided

- **Drifting away:** boots pull from any distance, so turning them on always brings you back. Going far outside the arena kills you.
- **Camera with boots off:** you keep your orientation and look freely in any direction. It only re-levels when the boots are on.
- **Gravity:** full strength at ground level and weaker with distance. How quickly it fades is a server setting: a free number on a slider, with suggested values in the config file's comments.
- **Order after the MVP:** gameplay first: movement, weapons, the map, then bots written by hand. For 1v1 and up to 4 players. Two more asteroids, and a balance between open space and structures.
- **Steering with boots off:** none. Only guns, and later the jump pak and grapple, change your path. Air strafing needs the boots on.

## Open decisions

Each has a default, so none of them blocks Phase 0.

| # | Decision | Default | Needed by |
|---|---|---|---|
| 1 | How does look-directed pull work? | Start with nearest-only, then try picking one asteroid by looking at it | Tabled |
| 2 | Is ammo limited? | Decided: magazines with reloading now, a limited total once there's ammo to pick up | Phase 10 |
| 3 | Does your own rocket hurt you? | Yes, at reduced damage, like Quake | Phase 2 |
| 4 | How many lives, and who wins at 10 minutes? | 20 lives, and since 24 December 2026 the most points win: kills, more for several in a row, and half a kill for each life left. All of it is settings. | Phase 4 |
| 5 | How many players? | Decided: design for 1v1 and up to 4. Servers still let 8 in. | Phase 7 |
| 6 | Does health come back during a life? | No, for now. Slow recovery and health for kills are both server settings to try in a playtest. Without either, every rocket jump costs you for good. | Phase 5 |
| 7 | Jump pak, grapple, or both? | Decided: both | Phase 8 |
| 8 | Does the shotgun fire projectiles? | A setting for the speed of its pellets, so that you can compare | Phase 9 |
| 9 | What counts as a structure? | Decided: cover and things to stand on, outside. No insides for now | Phase 10 |
| 10 | Are there health packs? | Yes, at a few places | Phase 10 |
