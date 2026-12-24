# Running an Orbifrag server

A server hosts matches that anyone can join, with no window and nobody playing at it: one, or several at once with
[rooms](#rooms). Players join with
`orbifrag join ADDRESS`, or through the menu. Browsers can join too, if the server is told its public address.

## Getting it

For Linux, from [the newest release](https://github.com/ifkb99/orbital-frag/releases/tag/newest):

- `orbifrag-server-pc.tar.gz` for ordinary PCs and most rented servers.
- `orbifrag-server-arm.tar.gz` for small computers with a 64-bit system on ARM, such as a Raspberry Pi 4.

They need a system from 2022 or newer, such as Debian 12, Raspberry Pi OS 12 or Ubuntu 22.04. Unpack one, and start `./orbifrag-server` in its
folder. It always has to be the same version as the players' game, so get the new one when they update. There's also a
[Docker image](#with-docker) for both.

## Starting it

From a download or a build:

```sh
orbifrag-server                          # desktop players only, on UDP port 5888
orbifrag-server browsers 203.0.113.7     # browsers too, on the next port (5889)
orbifrag-server --port 6000              # another port
orbifrag-server --help
```

`203.0.113.7` stands for the machine's public IP address. Open UDP 5888 (and 5889 for browsers) in the firewall.
With `browsers`, the server writes `browsers/server.json`, which the website needs so that browsers trust it.

With `browsers`, the server also only lets in players with a ticket, which it makes for each connection, so that
nobody on the way can read or change what's sent. It hands them out on TCP port 5890 (two after the game's), and the
website has to pass them on over HTTPS at `/browsers/token`, as `deploy/nginx.conf` does. Keep that port closed to
everyone else: a ticket holds the keys for its connection. The desktop game asks a website for one when it joins by
the website's name; joined by address, it can't get into such a server. Without `browsers`, anyone gets in, with
the key everyone knows: fine on your own network.

`deploy/README.md` explains how the public server does all that.

While developing, `cargo serve` does the same as `orbifrag-server`.

The server reads its files from the folder it was started in:

- `server.toml`: the rules, explained below. Without it, the server uses its built-in defaults.
- `map.toml`: where the asteroids, structures, starting places and items are. It reloads as soon as you save
  it, and everyone in the match gets the new map.
- `settings/server.toml`: your own changes on top of `server.toml`. Only the settings you put in it count, so it can
  be just a few lines, such as `bots = 2.0`.
- `settings/maps/`: maps of your own, one file each. [How to make one](https://github.com/ifkb99/orbital-frag/tree/main/maps).
- `settings/map.toml`: a map of your own, used instead of `map.toml`.

After each match the players vote for the next map, among Arch, Slingshot, Leviathan, Shoal, Two Worlds, Perigee, and then those in
`settings/maps/`. Arch is the one in `map.toml`, or in `settings/map.toml` if there is one; the others are built in. If nobody
votes, the next one in that order comes. `maps` in `settings/server.toml` picks which ones are in the vote, and their order, such as
`maps = ["my_map", "slingshot"]`. With more than nine, each vote is about the next nine.

Players can also ask for a vote during a match, with `/rtv` in the chat. Once half of them have, everyone has 20 seconds to vote. If
more than half of all players want another map, a new match begins there at once. After that, it takes a minute until they can ask again.

Some maps are for duels, such as Perigee: `players = 2` in the file. Bots only fill such a map up to two, and it isn't in the vote when more
than two people are there. `map perigee` goes there whoever is on.

A new file in `settings/maps/` is in the vote from then on, without a restart. Saving a map that the server already has goes to it right
away, whichever is on. A file with a mistake is left out, and the log and the `map` command say what's wrong with it.

- `logs/`: what happened, one file each time the server starts. Rooms have a folder each, such as `logs/vesta/`.
- `recordings/`: matches, if you ask for them, as explained below.

`server.toml` is only read when the server starts, so restart it after a change.

## Recording matches

With `record_matches = 1` in `settings/server.toml`, the server writes down each match that has people in it: where everyone was, four times
a second, who shot and hurt whom with what, which items were taken, the votes, and when someone left. It's for finding out where people really
go, and what they never use. Matches with only bots are left out.

- One file per match in `recordings/`, about 1 MB for ten minutes with eight players. Rooms have a folder each.
- No names, addresses or chat: only "person 1" and "bot 2", numbered anew in every file. The start page says that matches are recorded, and
  everyone who joins gets a line in the chat.
- Files go after 30 days, and the oldest sooner if all of them take up more than 200 MB.

To look at them, open `matches.html` in a browser and drop the files or the whole folder on it. It's in `tools/` in the repository, and
next to `orbifrag-server` in the downloads. Nothing leaves your computer.

- **People, Bots, Everyone** at the top decides whose paths, shots, items and times you see. It starts with people only.
- Next to it, choose which deaths are marked: a person killed by a person, by a bot, and so on.
- Matches on the same map are added up. Click one to see only that, and to play it back.
- What nobody used is in orange in the lists on the right.

## Is the computer quick enough?

A server works out everything 64 times a second, so it has 15.6 ms for each of these ticks. `status` says how long they took:

```
Ticks: 1.7 ms on average, 5.5 in the slowest 1%, 9.0 at most, in the last minute. The limit is 15.6
```

Ask while a match with bots goes on, as bots cost the most. If more than 1% of the ticks take too long, everyone's game stutters, and the
server writes a warning to its log. Then set fewer `bots` in `settings/server.toml`, or `bot_plans = 1.0`, and `rooms_max = 1`.

## Rooms

A server started with `browsers` can have several matches at once, each in a room with a name: Ceres, Vesta, Pallas, Juno and so on.
Two lines in `server.toml` or `settings/server.toml` say how many:

- `rooms_min`: how many are always open, 1 unless you change it. With 0, the first one opens when someone wants to play.
- `rooms_max`: how many there can be at most, 4 unless you change it, and never more than 16. With 1 there's one match and nothing else
  running, which suits the smallest computers.

Whoever presses "Play online" gets into the room with the most people that has a free place. When all are full, another one opens,
and it closes again after five empty minutes. The settings are the same for every room, and each votes on its own maps. A map file that
you save goes to every room.

**Ports:** each room needs two UDP ports, from the server's own on. Four rooms use 5888 to 5895, so open all of those in the firewall, and in
`compose.yml`. **If only 5888 and 5889 are open, set `rooms_max = 1`.** Otherwise the second room opens where nobody can reach it.

Each room is a program of its own. If one crashes, the others go on, and it starts again. The first program is the doorman: it opens and
closes rooms and hands out the tickets. When it stops, all rooms say goodbye to their players and stop too. It answers at
TCP port 5890 (two after the first room's), which only the website should reach:

- `/browsers/token` for a ticket, with `?room=vesta` for one room. It answers 409 when everything is full, 410 when there's no such room (any
  more), and 503 when something is wrong. A ticket has the address and the token, each on a line of its own. With several rooms,
  the fingerprint of the room's certificate and its name follow.
- `/browsers/rooms` for the list, with each room's map, people and bots. The page shows it, and `?room=vesta` after the page's address is a
  link to that room.

With `rooms_max = 1`, there's no list (404), and a link to any room leads to the one match. A server without `browsers` always has one
match.

## With Docker

The image already has the project's `server.toml` and `map.toml`. To change settings without building a new image,
put your own files in a folder and mount it read-only at `/home/player/settings`:

```yaml
services:
  server:
    image: ghcr.io/ifkb99/orbifrag:server-<commit>
    ports:
      - "5888:5888/udp"
    volumes:
      - ./settings:/home/player/settings:ro
```

```sh
mkdir settings
printf 'bots = 2.0\nlives = 10.0\n' > settings/server.toml
docker compose restart server
```

The public server works the same way: `deploy/compose.yml` mounts `~/orbifrag-deploy/settings`. A deploy replaces
the image, but not that folder.

To check that a file was read, look for `Loaded settings/server.toml` in the log (`docker compose logs server`). A
setting with a typo is named there too, and the rest still loads.

## Commands

Whoever can log in to the server's machine can tell the running server what to do, without a restart:

```sh
docker compose exec server orbifrag-server command status       # one command
docker compose exec server orbifrag-server console              # many: type them, then exit
```

Without Docker, run `orbifrag-server command status` from the folder the server runs in (add `--port` if it isn't
5888). A server started in a terminal also reads commands typed there.

| Command | |
|---|---|
| `status` | the match, who is in it with their ping, and how long ticks take |
| `kick NAME` | removes someone. Their game says so, and everyone else is told. They can join again: there's no ban yet |
| `restart` | a new match, without results for this one |
| `map` | which maps there are, which one is on, and what's wrong with map files |
| `map NAME` | a new match on that map, such as `map slingshot`, without waiting for a vote |
| `map file` | reads the map files again, and says what's wrong with them. It also does that by itself whenever one is saved |
| `say TEXT` | tells everyone, in the chat, as `[server] TEXT` |
| `settings` | every setting and its value |
| `NAME` | a setting's value and what it does, such as `bots` |
| `NAME VALUE` | changes a setting, such as `bots 2` |
| `help` | all of these |

With several [rooms](#rooms), a command goes to one of them, by its port: 5888 is the first, and `--port 5890` the second, as in
`orbifrag-server command status --port 5890`. The log says which port each room has. Commands typed in the server's own terminal
only work without rooms.

A setting changed this way lasts until the server restarts. To keep it, put it in `settings/server.toml` too. Some,
such as `lives` and `match_minutes`, count from the next match, which `restart` starts. `tick_rate` only counts
when the server starts.

Commands go through a file in the server's folder, `orbifrag-5888.sock`, which only the server's own user can use.
Every command and its answer is in the log.

## The settings

Every setting is a number. `server.toml` explains each one next to its value; this is the overview. Settings marked
"next match" only change when a new match starts.

### Map

- `cover`: how much of `map.toml`'s cover is there, from 0 (only the asteroids) to 3 (crowded).

### Movement

The mag boots pull you towards the nearest asteroid. With them off, you keep your speed and direction.

- `gravity`: how hard the boots pull at ground level, in m/s².
- `gravity_falloff`: how quickly that fades with height. 0 is the same everywhere, 2 is like real gravity.
- `gravity_minimum`: the pull never gets weaker than this, so turning the boots on always brings you back.
- `orbit_drag`: slows sideways drifting high up, so you land instead of circling. 0 allows orbits.
- `run_speed`, `run_acceleration`, `friction`, `stop_speed`: running on the ground.
- `jump_speed`: how fast you leave the ground.
- `air_speed`, `air_acceleration`: air strafing and bunny hopping. Small values make it a skill.

### Jump pak and grapple

- `pak_charges`: bursts you can save up. 0 turns the pak off.
- `pak_refill`: seconds until a burst is back.
- `pak_item_first`, `pak_item_every`: minutes into a match until the two upgrades for the pak appear (one more burst,
  and a faster refill), and between new ones after that. Without an end to the match, they're there from the start.
  You keep them until you die. `pak_item_every = 0` means there are none.
- `pak_item_refill`: seconds until a burst is back, with the faster refill.
- `pak_push`, `pak_length`: how much speed a burst gives, and over how long.
- `grapple_range`: how far the grapple reaches. 0 turns it off.
- `grapple_delay`: seconds between letting go and the next hook.

### Weapons

- `weapon_switch`: seconds before you can shoot after switching.

Each weapon has the same kinds of settings, with the prefix `rocket_`, `shotgun_` or `revolver_`:

- `_speed`: how fast its shots fly. 0 is instant (shotgun and revolver only).
- `_delay`: seconds between shots.
- `_damage`: per rocket, pellet or bullet. Players have 100 health.
- `_knockback`: the speed a hit gives whoever it hits. A rocket at your feet is the rocket jump.
- `_recoil`: the speed firing pushes you back by (not for rockets).
- `_magazine`: shots before reloading. 0 never has to.
- `_reload`: seconds to reload. Rockets go in one at a time.
- `rocket_backblast` and `rocket_backblast_reach`: damage right behind the rocket launcher when it fires, and how far that reaches.

The sledgehammer works differently:

- `hammer_damage`: damage for each m/s it hits with, which is how fast you and the other pass each other.
- `hammer_swing`: speed that a swing adds to that. Held out after the swing, it adds none.
- `hammer_knockback`: how fast it knocks them away, as a part of the speed it hits with.
- `hammer_reach`: how far it reaches, in m.
- `hammer_delay`: seconds between swings.

And some of their own:

- `rocket_self_damage`: how much of its damage your own rocket does to you. 0.3 is 30%.
- `rocket_blast_radius`: how far the blast reaches.
- `shotgun_spread`: how wide the pattern of its 12 pellets is, in degrees.

### Health

- `health_recovery`: health back each second while alive. 0 is never.
- `health_for_kill`: health back for each kill.
- `health_pack`: health from a pack. 0 removes them. `map.toml` says where they are.
- `health_pack_delay`: seconds until a pack is back.
- `armor_pack`: armor from a pack, which takes damage in place of health. 0 removes them.
- `armor_most`: the most armor you can have.
- `armor_pack_delay`: seconds until an armor pack is back.

### Match

- `lives`: how often you can die before you're out (next match). Once only one is left, the most points win. 0 means no matches,
  just fighting without end.
- `life_points`: points for each life someone has left. A kill is 100. The more, the more it pays to be careful.
- `streak_points`: what each kill since the last death adds to the next one. With 25: 100, 125, 150 and so on, without a limit.
- `bots`: how many bots play while anyone is on the server. They all go when nobody is left. 0 means none. Only
  on `orbifrag-server`: whoever hosts from the game's menu adds bots there.
- `bot_mode`: 0 is **seeding**: bots until there are `bots` players, so one leaves for each person who joins, which
  suits a server where people want to play each other. 1 is **active**: `bots` bots stay, and only leave to make room
  once the server's 8 places are full. On a map for duels, both stop at its two places.
- `bot_level`: how good bots are. 1 is **easy**: slow and unsteady, and keeps fighting when hurt. 2 is **middle**:
  shoots rockets at your feet, and backs off when hurt. 3 is **hard**: quicker and steadier, and hides to reload when hurt. Bots already
  playing change at once. Each bot also has a habit, which is in its name: the **Grudge Bot** goes for whoever killed
  it last, the **Brawler** likes the shotgun and being close, the **Marksman** the revolver and keeping its
  distance, the **Careful** one heals early, and the **Rocket Bot** likes rockets.
- `bot_plans`: how many bots can plan their next moves in the same tick, at most. Planning is what costs a server
  most. Each bot has a turn of its own 8 times a second, so this only matters when many need a plan at once, as at the
  start of a match. 1 suits the smallest computers: then the last of eight bots starts moving an eighth of a second later.
- `match_minutes`: the longest a match lasts (next match). Then most points wins. 0 is no limit.
- `countdown`: seconds to warm up once there are two players.
- `results_delay`: seconds the results stay up before the next match, which is also how long people can vote for a map.
- `respawn_delay`: seconds between dying and coming back.
- `arena_radius`: drift further than this from the middle, and you die.

### Network

- `tick_rate`: how often a second the game works out what happens: 64, 96 or 128. More means hits are more exact
  and others see you a little sooner, but every computer has more to do. Read when the server starts.

## Examples

Always two bots to play against, however many people come:

```toml
bots = 2.0
bot_mode = 1.0
```

A quick duel with no bots:

```toml
bots = 0.0
lives = 5.0
match_minutes = 5.0
```

Floatier movement, with weaker gravity that fades like the real thing:

```toml
gravity = 15.0
gravity_falloff = 2.0
```

Health that comes back on its own, instead of packs:

```toml
health_recovery = 2.0
health_pack = 0.0
```
