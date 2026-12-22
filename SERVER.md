# Running an Orbifrag server

A server hosts one match at a time that anyone can join, with no window and nobody playing at it. Players join with
`orbifrag join ADDRESS`, or through the menu. Browsers can join too, if the server is told its public address.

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
- `settings/map.toml`: a map of your own, used instead of `map.toml`.

After each match the players vote for the next map, among Arch, Slingshot, Leviathan, Shoal and Two Worlds. Arch is the one
in `map.toml`, or in `settings/map.toml` if there is one; the others are built in. If nobody votes, the next one in that order
comes. Saving a map file goes to that map right away, whichever is on.

- `logs/`: what happened, one file each time the server starts.

`server.toml` is only read when the server starts, so restart it after a change.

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
| `status` | the match, and who is in it with their ping |
| `kick NAME` | removes someone. Their game says so, and everyone else is told. They can join again: there's no ban yet |
| `restart` | a new match, without results for this one |
| `map` | which maps there are, and which one is on |
| `map NAME` | a new match on that map, such as `map slingshot`, without waiting for a vote |
| `map file` | reads the map file again. It also does that by itself whenever it's saved |
| `say TEXT` | tells everyone, in the chat, as `[server] TEXT` |
| `settings` | every setting and its value |
| `NAME` | a setting's value and what it does, such as `bots` |
| `NAME VALUE` | changes a setting, such as `bots 2` |
| `help` | all of these |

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

- `lives`: how often you can die before you're out (next match). The last one standing wins. 0 means no matches,
  just fighting without end.
- `bots`: how many bots play while anyone is on the server. They all go when nobody is left. 0 means none. Only
  on `orbifrag-server`: whoever hosts from the game's menu adds bots there.
- `bot_mode`: 0 is **seeding**: bots until there are `bots` players, so one leaves for each person who joins, which
  suits a server where people want to play each other. 1 is **active**: `bots` bots stay, and only leave to make room
  once the server's 8 places are full.
- `bot_level`: how good bots are. 1 is **easy**: slow and unsteady, and keeps fighting when hurt. 2 is **middle**:
  shoots rockets at your feet, and backs off when hurt. 3 is **hard**: quicker and steadier, and hides to reload when hurt. Bots already
  playing change at once. Each bot also has a habit, which is in its name: the **Grudge Bot** goes for whoever killed
  it last, the **Brawler** likes the shotgun and being close, the **Marksman** the revolver and keeping its
  distance, the **Careful** one heals early, and the **Rocket Bot** likes rockets.
- `bot_plans`: how many bots can plan their next moves in the same tick, at most. Planning is what costs a server
  most. Each bot has a turn of its own 8 times a second, so this only matters when many need a plan at once, as at the
  start of a match. 1 suits the smallest computers: then the last of eight bots starts moving an eighth of a second later.
- `match_minutes`: the longest a match lasts (next match). Then most lives wins, then most kills. 0 is no limit.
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
