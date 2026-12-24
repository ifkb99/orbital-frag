# Making a map

A map is one text file. Only whoever hosts needs it: everyone who joins gets it from them, in browsers too.

## Your first one

1. Next to the game (or the server), make a folder `settings`, and in it one called `maps`.
2. Copy a map in there and give it a name of its own, such as `settings/maps/my_map.toml`. Good ones to start from are the
   game's own `map.toml`, or any file in [this folder](https://github.com/ifkb99/orbital-frag/tree/main/maps).
3. Change its first line that isn't a comment, which is what people read, and add who made it if you like:

   ```toml
   title = "My Map"
   author = "Ana"
   ```

4. Start "Practice alone", then save the file in your editor. The game goes to that map, and again every time you save it.

That's all. When you host, your map is in the vote after each match, after the game's own ones. Practice and matches
start on Arch, unless `server.toml` next to the game says `maps = ["my_map"]`.

The menu (Esc) shows where you're standing the way it's written in a map, so you can fly somewhere, look, and
write it down. [`map.toml`](../map.toml) explains every part, each where it's used: asteroids, structures, items and places
to start.

## Good to know

- **File names** can have letters from a to z, digits and `_`, up to 32 of them. Titles can have up to 20 letters.
- **A mistake** never stops the game. The menu says which file, which line and what's wrong, and so does the server's log.
  Until it's fixed, the map stays as it was the last time it worked, or is left out.
- **Limits:** 1 to 20 asteroids with a radius of 3 to 200 m, at least 8 places to start, and 500 other things in all.
- **Weak computers** have to be able to play it too. The game's own maps have 10 to 60 structures.
- **Bots** need nothing from the map to find their way around.
- **A map for duels** says `players = 2` under its title, and 3 to 8 work too. Bots then only fill it up to that many, and it's not in the vote
  when more people are there. If someone else joins, they can still play.
- **The time trial** is always on Arch as it comes with the game, or times couldn't be compared.
- **A map with the name of one of the game's own** takes its place, such as `settings/maps/shoal.toml`. For Arch, `map.toml`
  and `settings/map.toml` work too, if there's no `settings/maps/arch.toml`.

## On a server

- **Adding one:** put it into `settings/maps/`. The server notices within a second, and the match goes on. It's in the next vote.
- **Changing one:** saving a map that the server already has goes to it right away. To change maps without
  disturbing a match, wait until nobody is there.
- **Choosing:** `maps` in `settings/server.toml` says which maps people vote for, and in which order. The first one is
  where the server starts:

  ```toml
  maps = ["my_map", "slingshot", "arch"]
  ```

  Without it, they vote for all. With more than nine, each vote is about the next nine.
- **Going to one now:** `orbifrag-server command map my_map`. `command map` lists them all, and what's wrong with any of them.

What makes a map fun is in [MAPS.md](../MAPS.md), and the pages next to this one show how two of them were designed.
