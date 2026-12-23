# What's next

Directions from 22 December 2026, in the order to build them. `IDEAS.md` has everything else.

**The thought behind the order:** the hard part isn't spreading out a crowd, it's getting two people into the same
match. So what makes it easy to bring a friend comes first, and what teaches us about real matches comes before more maps.

| # | Direction | The question it answers | Difficulty | Doubt |
|---|---|---|---|---|
| 1 | Rooms with invite links | Does one link get a friend into your match within a minute? | 3 | Low |
| 2 | Recording matches | Where do people really go, fight and die? | 2 | Low |
| 3 | Challenge links | Is it fun to play against someone who isn't online now? | 3 | Medium |
| 4 | Watching live | Does the game look alive to someone who just arrived? | 3 | Medium |
| 5 | Replay of the best moment | Do people laugh, and show it to others? | 4 | Medium |

Difficulty and doubt mean the same as in `IDEAS.md`. New maps come after 2, once there are recordings to learn from.

## 1. Rooms with invite links

One server program for each room, which votes on the next map after each match. A link shows everyone on the server and leads
into a room, in the browser and in the desktop game. Another room opens when the others are full.
The plan is in [ROOMS.md](ROOMS.md).

## 2. Recording matches

The server writes down what happened: where people were, a few times a second, who killed whom with what and from
where, which items were taken, and when people left. A small tool draws that over the map.

Built: `record_matches` in `server.toml` turns it on, and `tools/matches.html` shows the files. [SERVER.md](SERVER.md#recording-matches) explains both.

- It should be there **before** the first playtest, or that playtest teaches us less than it could.
- Watch for what people never use: a weapon, an asteroid, an item.
- Bots are marked as bots, as they already told us what they can.
- No names in the files, only "person 1" and "bot 2", and old files are deleted. The page says that matches are recorded.

## 3. Challenge links

After a time trial, "Challenge a friend" gives you a link. Whoever opens it races your ghost, and can send one back.
It needs only one person online at a time, which suits a small game.

- The ghost has to be stored somewhere: a run is too long for a link. The server keeps it, with a limit on size and number.
- Between friends, a time can be taken on trust. A public leaderboard can't: for that, the server has to check the run.
- Ghosts belong to a course, so a link stops working when the map or the movement changes. It has to say so kindly.
- It uses the same links as 1, so it comes after it.

## 4. Watching live

The title screen shows a real match from a room, or bots playing when nobody is there. One key takes over from a bot.

- Watching takes no place in the match. Today everyone who connects gets a player, so this is the new part.
- It could also work on a phone, which can't play yet. Nobody has tried how well the game runs on one.
- A delay of a few seconds, or a camera that isn't tied to one player, so that nobody uses it to spy.

## 5. Replay of the best moment

During the 12 seconds of results, everyone sees the winning kill again, or the longest rocket hit. Later, a clip to
share. The most fun of the five and the most work: the game has to keep the last seconds of everyone's movement and
shots, and show them while the real match goes on. The time trial's ghost is a small version of it.
