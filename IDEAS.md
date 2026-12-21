# Ideas, ranked by difficulty

Everything from `PLAN.md` that isn't built yet, ranked by difficulty, not in an order to build it. Phases 7 to 11 in `PHASES.md` were made from it: 6, 8, 9, 11, 12 and 16, and the parts of 21, 22 and 26 that one good map needs. The rest waits here.

**Difficulty** is how hard it is to build in the code as it is now:

| | Means |
|---|---|
| 1 | Small change in one or two places |
| 2 | One contained feature, done in a way we've done before |
| 3 | Touches several parts, or the networking needs care |
| 4 | Changes something that much of the game relies on |
| 5 | A project of its own |

**Doubt** is how likely it is that we build it and it turns out wrong, because it isn't fun or works differently than expected. High doubt needs a cheap experiment first, however easy it is to build.

## The ranking

| # | Idea | Difficulty | Doubt | Needs first |
|---|---|---|---|---|
| 1 | Scroll wheel for boot strength | 1 | Medium | |
| 2 | Health from kills or over time | 1 | Medium | A playtest. Kills give 50 since 20 December; over time is still off |
| 3 | Title screen with logo and floating level (built) | 2 | Low | |
| 4 | A nearby sun, dark sides of asteroids | 2 | Low | Best as part of a new map |
| 5 | Find LAN games automatically | 2 | Low | |
| 6 | Jump pak (built) | 2 | Medium | |
| 6a | An extra pak charge as a pickup | 1, after 8 | Medium | 8. Everyone has one charge since 21 December |
| 6c | Faster pak recharge as a pickup | 1, after 8 | Medium | 8 |
| 6b | Pak bursts straight up and down | 1 | Medium | |
| 7 | Announcer voice | 2 | Medium | Someone's voice, or a synthetic one |
| 8 | Weapon, health and armor pickups | 2 | Medium | |
| 9 | Simple computer opponents, written by hand | 2 | Low | |
| 10 | Training mode | 2 | Medium | Final movement |
| 11 | General projectiles, and the shotgun as one (built) | 3 | Low | |
| 12 | Machine gun (built) | 2, after 11 | Medium | 11 |
| 13 | Player models with a clear silhouette | 3 | Low | |
| 14 | Teams, with colors | 3 | Low | 13 helps |
| 15 | More match types | 3 | Medium | 14 for team ones |
| 16 | Grapple to asteroids (built) | 3 | High | |
| 17 | Instakill melee at high speed | 3 | High | |
| 18 | Heat-up laser | 3 | High | |
| 19 | Music | 3 | High | |
| 20 | Server browser | 3 | Low | |
| 21 | Several maps, loaded from files | 3 | Low | |
| 22 | Asteroids that aren't round | 4 | Medium | 21 |
| 23 | Grapple to players | 4 | High | 16 |
| 24 | Many lobbies on one machine, with queues | 4 | Low | 20 |
| 25 | Asteroids with insides and structures | 4 | High | 22 |
| 26 | Really good level design | 4 | High | 25, and final movement |
| 27 | Trained AI opponents with difficulty levels | 5 | High | 9, and final movement, weapons and maps |
| 28 | Paid servers in any region | 5 | High | 20, 24 |
| 29 | Under 1 MB and 16 MB of memory | 5 | | Giving up Bevy |
| 30 | Names that people choose (built) | 2 | Low | |
| 31 | Chat | 2 | Low | 30 |
| 32 | Server commands from the VPS | 2 | Low | |
| 33 | Server commands in the game, for admins | 3 | Medium | 31, 32 |

Already built from `PLAN.md`: kill feed, scoreboard, updates from the menu, timer, gun, hit and death sounds, boots powering up and down, settings, direct connect.

## Movement

These three and the boots are the core loop. Everything else is tuned around them.

**1. Scroll wheel for boot strength.** The boots become a number instead of on or off, in the inputs and in `movement.rs`. The doubt is whether anyone adjusts it during a fight, when on and off is one click. Scroll is also how most people switch weapons.

**6. Jump pak.** A key, a charge that refills, and a push. The code is much like weapon recoil, which already works over the network. The doubts are design: which way it pushes, how it differs with the boots on and off, and whether it makes rocket jumps pointless.

**6a. An extra charge as a pickup.** Everyone starts with one charge, since 21 December, and finds another on the map, which gives people a place to fight over. Without it, dodging twice in a row is gone. Open: is it lost when you die?

**6c. Faster recharge as a pickup.** The same, for how long a charge takes to come back (8 s). For both, `Pak` needs to know what its player has picked up: the charges and the refill time are the same for everyone now.

**6b. Bursts up and down.** Now you have to look up or down for that. Ways to try, all small:
- Space or another key together with Shift: up or down, as your body is turned.
- Tapping a direction twice. Easy to do by accident while strafing, and it delays nothing only if the first tap already moves you.
- Ctrl for down. In a browser, Ctrl with W closes the tab, and a page can't prevent that. So it can't be the only way.

**16. Grapple to asteroids.** The rope is easy to add to `movement.rs`, and the network replays it like everything else there. Making it feel good is the hard part: does it pull you, or do you swing? How does it end? Expect many tries. It also competes with the boots, which already bring you back from anywhere.

**23. Grapple to players.** Now two people's movement depends on each other. Each machine guesses what the other player does until it hears from them, and a rope turns every wrong guess into a tug on yourself. Worth trying only once 16 is fun.

## Weapons

**11. General projectiles.** `PLAN.md` says that everything except lasers fires projectiles. The shotgun doesn't: its pellets hit instantly, up to 200 m away. Rockets are the only projectiles, and their code knows nothing else. Make that general first, then the shotgun and machine gun are mostly numbers. Watch the traffic: a player's whole list of rockets is sent again whenever it changes, which is too much for a fast gun. Pellets that take time to arrive also change how the shotgun feels.

**12. Machine gun.** Small after 11. Its constant recoil is also an engine, so holding the trigger flies you around. That could be the best or the worst thing about it.

**17. Instakill melee at high speed.** Simple rule, hard to make fair. At 60 m/s and a ping of 60 ms, the two players are several meters apart from where each thinks the other is. Someone will die to a hit they never saw. It needs a generous reach and a clear warning, and the rule must be clear: speed towards each other, not just speed.

**18. Heat-up laser.** The heat per target is easy. Staying on target is the problem, because other players are shown where the game guesses they are, and they jump a little when they turn. Rockets hide that, a beam doesn't. It's also the only weapon that wouldn't push you.

**8. Pickups.** The host already decides who gets hurt, and can decide who picks something up the same way. Where they are and how often they return decides where everyone fights, so they belong with the maps.

## Maps

**21. Several maps, loaded from files.** Now the three asteroids are constants in `arena.rs`, and the starting places, camera and first view use them directly. A map file has to hold all of that, and the server has to tell players which one it is.

**22. Asteroids that aren't round.** The boots need to know which way is down and how high you are. Today both come from the center of a sphere, in one function, `attraction()`. That's a good place to change it, but running, hopping, levelling the camera and fading gravity all rely on the result being smooth. On a bumpy surface it isn't, unless we smooth it. Another risk: today's shapes are simple enough that every computer gets the same answer. With rough shapes, browsers and desktops could disagree more often.

**25. Insides and structures.** Between a floor and a ceiling, which way is down? Today's rule, the nearest surface, would flip you over in the middle of a corridor. This brings back the tabled idea of looking at what should pull you. It needs a rule that people understand without being told, and it's the biggest open design question on this list.

**26. Level design.** The code isn't the difficulty. It takes building, playing with people and throwing away, many times. It also needs a way to make maps quickly, such as Blender or an editor in the game.

**4. A sun.** The light already comes from one side. This adds the sun itself, and real shadows if slow browsers can take it.

## Matches and opponents

**14. Teams** and **15. match types.** The rules assume that everyone is alone and the last one standing wins. Teams touch the score, the starting places, friendly fire, the screen and the menu. After that, each new type is a 2. A type that uses the movement, such as a race or keeping hold of an asteroid, suits this game better than flags.

**9. Simple computer opponents.** A bot only has to fill in the same inputs that a keyboard does, and my load tests already do that badly. One that aims, leads its shots and dodges is useful at once: for practice, empty servers, and testing everything else on this list. It's also the yardstick for 27.

**27. Trained AI.** The groundwork is better than usual. The simulation runs without graphics, at about **175 times real time on one core**, measured with 8 players shooting, and this machine has 24 cores. A small network can run inside the server without adding a large library. What makes it a 5:
- It has to be trained again whenever movement, weapons or maps change, so it comes last.
- Finding rewards that lead to good play takes experiments, and many fail.
- Winning is easier to train than being fun to play against. Difficulty levels need slower reactions and worse aim, not just less training.
- Insides of asteroids make it much harder to tell the AI what's around it.

**10. Training mode.** Scripted lessons are easy, but every change to movement breaks them.

## Looks and sound

**13. Player models.** Simple shapes without animation would be a 2. Animation, and the Bevy parts for it, make it a 3. The body is a ball for a reason: it can't get stuck while turning on a curved surface. So the model should roughly fill that ball, or hits will look wrong.

**7. Announcer.** Playing a recording is easy. Where the voice comes from, and whether we're allowed to use it, isn't. Needs Bevy's audio file support, which we left out to keep the game small.

**19. Music.** Playing it is a 1. Making it is the difficulty: either you compose it, we license it, or the game makes it itself, as it does with the sounds. The last one fits the project and the download size, but generated breakcore that's actually good is a gamble. A file adds a few MB to a 7.8 MB download.

**3. Title screen (built).** The menu already floats above the asteroids. The logo is in `client/src/logo.rs`.

## Servers

**5. LAN games.** Computers shout on the local network and hosts answer. Browsers can't do this.

**20. Server browser.** A small service: servers sign in every few seconds, players get a list. It can also pass on what browsers need to connect, so that browsers could join anyone's server, not only ours. On security:
- Check that a server answers at its address before listing it, otherwise the list could send traffic to someone who never asked for it.
- Limit how many servers one address can list, and how often.
- Treat names as hostile text.
- Listing a server makes its owner's address public. Tell them.

**24. Many lobbies.** The code assumes one match per program: one set of rules, one physics world, one list of players. Changing that would be a 5. Starting one program per match is far simpler, and cheap: an empty server has about 14 MB of memory of its own and uses a tenth of a core (measured with a development build). The work is in starting and stopping them, sending players to the right one, and keeping friends together, which needs some kind of identity.

**28. Paid servers.** Payments, accounts, refunds, taxes, abuse, support, and being responsible when something breaks at night. The code is the small part. It only makes sense when people already want to play.

## People and admins

These three build on each other. Names come first, because chat, the kill feed and commands all need to say who.

**30. Names.** Built: a box on the start screen and on the browser page. The server cleans the name up and adds a number when it's taken, and the scoreboard, the kill feed and the announcements show it. Only plain letters, digits and a little punctuation, because the game's font has nothing else: other alphabets need a bigger font, which makes the download bigger. Each connection names itself once. Still open: a person can call themselves "Bot 2". What it was planned as: a text box in the menu, saved with the other settings, and sent when joining. The server checks it, as it's text from strangers: a length limit, no line breaks or invisible characters, and a number added when two people pick the same one. Players are now called "Player 2"; the scoreboard, the kill feed and the announcements would show the name instead.

**31. Chat.** Built (Phase 15), with a mute that only hides someone on your own machine. What it was planned as: Enter opens a line at the bottom, and messages appear above the kill feed for a few seconds. The server passes them on to everyone, with the sender's name added by the server, never taken from the message. Limit how often one person can send, and how long a message is. A way to mute someone. Bots don't talk, at least at first.

**32. Server commands from the VPS.** Built (Phase 16, `SERVER.md`): `docker compose exec server orbifrag-server command ...` or `console`, through a socket file, and from the terminal when the server runs in one. A changed setting lasts until the server restarts, not just the match, and a kicked player can join again. What it was planned as: the safest first step: whoever can log in to the VPS is the admin, so nothing needs a password. The server reads commands from its terminal: `docker attach`, or `docker compose exec server orbifrag-server-command ...`, which passes them to the running server through a file or a local socket. Commands to start with:
- `bots N`, and any other setting, for the rest of the match: what `settings/server.toml` does now, without a restart.
- `kick NAME`, `restart` (a new match), `map` (load `settings/map.toml` again), `status` (who is there, their ping).

**33. Commands in the game.** Chat lines that start with `/`, such as `/bots 2`. Who may use them is the hard part:
- **A password.** `/login PASSWORD` once, then that connection is an admin until it leaves. The password lives in `settings/` on the VPS, in its own file, never in `server.toml`: every setting there is sent to everyone who joins. The catch: the desktop game's messages aren't properly encrypted yet (lightyear's netcode uses a key that's built into the game), so anyone who can watch the traffic could read the password. Browsers use WebTransport, which is encrypted. Fixing the desktop side means giving each server its own key, much like the certificate it already makes for browsers.
- **A code from the server.** The server writes a new admin code to its log each time it starts, and `/admin CODE` uses it. Nothing to configure, but the same problem with the traffic.
- **Accounts.** Signing in with something like Discord or GitHub and a list of admins. The right answer once there are strangers and several servers, and a project of its own (24, 28).

Start with 32, then the password once the desktop traffic is encrypted. A vote among the players (`/vote kick`, `/vote map`) needs no admin at all, and may be what a 4-player game needs most.

## Size

**29.** The browser download is 7.8 MB, nearly all of it Bevy. The game uses about 260 MB of memory of its own on the desktop, in a development build. 1 MB and 16 MB would mean writing our own engine: graphics, physics, networking and sound. The server is already close to 16 MB.

What's realistic without leaving Bevy is a 2: measure where the memory goes, drop more parts of the engine, and set a limit that the build checks, so that it doesn't grow unnoticed.

## What depends on what

- **Movement comes before almost everything.** Maps, weapons, training and AI are all designed around how people move. Changing it later means doing them again.
- **Projectiles (11) before new weapons**, and **map files (21) before any new map**.
- **The rule for "down" (25) before level design**, because it decides what a level can be.
- **Simple bots (9) depend on nothing** and help test everything else.
- **Trained AI (27) and paid servers (28) come last**, for different reasons: one needs a finished game, the other needs players.

## To settle before the plan

1. **Jump pak and grapple: both?** With the boots and recoil, that's four ways to move. Try each alone, and keep the second only if it adds something the first doesn't.
2. **Does anything besides guns work with the boots off?** We decided that only guns, the jump pak and the grapple change your path. Is that still right with a strong machine gun?
3. **Should the shotgun fire real projectiles,** as `PLAN.md` says, or stay instant?
4. **Which way is down inside an asteroid?** Worth a throwaway test room before planning any map.
5. **Where do the voice and the music come from?**
6. **What is this for?** Answered: playing with friends and maybe some strangers, 1v1 or up to 4. Gameplay first: movement, weapons, maps, then bots written by hand.
