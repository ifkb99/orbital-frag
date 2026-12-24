# Rooms with invite links: the plan

Direction 1 in [NEXT.md](NEXT.md), and ideas 20 and 24 in `IDEAS.md` in their smallest useful form. Steps 1 to 6 are built.

**The question:** does one link get a friend into your match within a minute, in the browser and in the desktop game?

**Not in it:** private rooms, waiting in a queue, servers on several machines, other people's servers in the list, accounts.

## What players see

- **The page** has "Play online", which picks a room for you, and under it the whole server: every room with its map, people and bots, and how
  many are playing in all.
- **A link** such as `https://orbifrag.nyaaa.fun/?room=vesta` opens the same page, with that room on top and one big button, "Join Vesta". So
  whoever follows it sees everything that's going on. It still takes that click: browsers only allow sound and catching the mouse after one.
- **Rooms are named after real asteroids:** Ceres, Vesta, Pallas, Juno and so on. Not after maps, because a room changes its map.
- **After each match, the room votes** on the next map.
- **In a room,** the browser's address bar is the link. The pause menu has "Copy invite link", in the desktop game too.
- **The desktop game** has the same list, and takes the same link in three ways:
  1. pasted into the box where the address goes now;
  2. typed after its name: `orbifrag join "https://orbifrag.nyaaa.fun/?room=vesta"`;
  3. clicked: "Open in the installed game" on the page. Windows and Linux first, then Macs.
- There's one kind of link for everyone. Whoever gets it may not have the game, and then the page is the right place.

The list doesn't show ping. All rooms are on one machine, so it would be the same for each.

## How it works

```
page or desktop game
  ├ which rooms are there? ─┐
  ├ a ticket for this room ─┴→ nginx → the doorman ── starts, stops and listens to ──→ rooms
  └ the match itself, UDP ───────────────────────────────────────────────────────────→ straight to the room
```

**A room** is a server program of its own, with one match and its own ports. One that crashes takes no other room with it, and
the system spreads them over the cores.

**The doorman** is one small program without a game in it. It does everything around joining:

- It opens and closes rooms, and starts one again that crashed.
- It knows them all: map, people, bots, places. The rooms tell it, and it answers with the list.
- It picks the room for "Play online", and hands out the tickets. A ticket already says which address to go to and holds the keys, so
  **the ticket is the routing**. Places it just gave away count as taken for a minute, so that friends who click together fit. They never make
  a room look full, though: otherwise anyone who asks for tickets all the time could lock everyone out.

**No packet router.** The doorman never sees a packet of a match. A router in the middle would have to receive and send every one again, which costs
the most on exactly the small machines we want to support, adds delay, and hides from the rooms who is who. Browsers' packets are encrypted,
so it couldn't even read them. What it would give us is one open port instead of two for each room. That isn't worth it.

**Balancing and handing out tickets aren't separate programs either.** Both need to know the same thing: which rooms there are and who's in them.

### When rooms come and go

In `server.toml`, only read by the server:

```toml
# How many rooms are always open, and how many there can be at most.
rooms_min = 1
rooms_max = 4
```

- **Play online:** the open room with the most people and a free place. Bots don't count, as they make room. With nobody anywhere it's the first
  one, so that the next person ends up in the same one.
- **All full:** another opens, with the next free name and the next map in the list. At the maximum, the page says that everything is full.
- **Players can't open rooms.** That only happens when the others are full. To play another map, they vote for it.
- **A link to a room that's full or gone** opens the page and says so, with the other rooms below.
- **Empty for 5 minutes, and more than the minimum are open:** it closes. Never with people in it, and nobody is ever moved.
- `rooms_max = 1` starts no doorman: it's the one program it is today, for the smallest machines.
- A server without a website stays at one room, because joining by address needs no tickets and no doorman. That's for playing at home.

These two aren't ordinary settings: those are sent to everyone who joins, and nobody else needs these. The file is read twice, once for
each kind, and saving the settings from the game must keep the lines it doesn't know.

### Maps and the vote

All of the game's own are on offer: **Arch** (a working title for `map.toml`), Slingshot, Leviathan, Shoal, Two Worlds and, since 24 December, Perigee. They're built into the program, so that hosting from
the game has them too. As before, `settings/map.toml` replaces Arch, and since 23 December files in `settings/maps/` join the list ([how](maps/README.md)). The name stays out of `Map`, which decides which ghosts count.

The vote is the one in `MAPS.md`: during the 12 s of results, everyone picks a map with a key. Most votes win, and a tie is drawn. Bots don't vote. If nobody does, the
next map in the list comes. The new one loads before the countdown. The map just played can be picked again.

### Ports

Two UDP ports for each room, from 5888: the game's, and the next one for browsers. Four rooms are 5888 to 5895. The doorman uses TCP 5890, where tickets
come from today, so nginx and older desktop games need nothing new: without a room, a ticket is for quick play.

Votes and `bot_plans` go over the network, so `PROTOCOL` became `..0019`, and desktop games have to update once. The menu already offers that.

## Small computers

Measured on 22 December on the development PC, five empty servers at once, in an optimized build from the day before:

| | Each |
|---|---|
| Start until it listens | about 20 ms (100 the first time) |
| Processor, empty | 4 to 5% of a core |
| Memory of its own | 10 MB, and about 45 MB that they share |
| Processor, 7 bots and 1 person (measured before) | 12% of a core |

So 16 busy rooms would be about two cores of that PC, and what an empty room costs matters most. Three things follow:

- **Rooms close when empty,** and `rooms_min = 0` is allowed: with 20 ms, the first one can open when someone wants to play.
- **Bots take turns planning.** (built) Planning is what costs a server most. Bots already took turns, but one without a plan made one at once, so at the start
  of a match all eight did in the same tick. Now `bot_plans` in `server.toml` says how many can, 2 unless you change it. Measured on the development PC with 8
  bots, where a tick may take 15.6 ms:

  | Plans in one tick, at most | Slowest tick | On average |
  |---|---|---|
  | Before: all 8 | 14 to 20 ms | 1.4 ms |
  | 2 | 4.5 ms | 1.4 ms |
  | 1 | 4 ms | 1.4 ms |

  It evens out the work, and doesn't make it less. If a Raspberry Pi needs less on average too, bots have to plan less often, or there have to be fewer of them.
- **We measure the slowest ticks,** not only the average, and on a small computer too.

**Restructuring the server into separate parts for packets and for the game?** Still no, also for 16 rooms. Bevy already keeps data in tables by kind, with separate
stages for receiving, bots, the game and sending. Factorio gains from more because it has a huge number of things to update. We have 8 players and some
rockets, and spreading a tick over threads took longer than the work itself. Many rooms are many small jobs, which separate programs already spread well. Worth asking again if
a match gets far more than 8 players, or if a tick is slow without bots.

## Steps

Each ends with something that works, and is tested here.

### 1. Bots take turns (built)

`bot_plans` in `server.toml`, 2 unless you change it. A bot whose regular turn it is goes first, then those without a plan. A bot alone does exactly what
it did.

### 2. The map vote (built)

`core/src/vote.rs`, for every match with others in it, also one hosted from the game. `map NAME` does it for admins.

### 3. The doorman and its rooms (built)

In `server/src`: `rooms.rs` decides, `doorman.rs` starts and stops the programs and answers the website, and `room.rs` is what a room does besides the match.
[SERVER.md](SERVER.md#rooms) says how to use it.

- The doorman starts its own program again for each room, and holds the other end of its input. The key goes in there, never on the command line, where other
  programs could read it. When that closes, the room says goodbye and stops, so none is left behind even if the doorman is killed.
- Rooms say who's there, their map, and the fingerprint of their certificate. Each has its own certificate, so the fingerprint comes with the ticket, in a third line. The fourth is the room's name.
- A crashed room comes back at once on the same map, and its tickets still work. If it can't start, it's tried after 1, 2, 4 and up to 60 seconds, and people go elsewhere.
- An empty room also waits for tickets that are still good, 10 minutes, as someone may be downloading the game.
- `server.toml` ships with 1 room, 4 at most. For trying things here, the root `compose.yml` has five rooms open, each on a different map.
- Tests: the decisions with a clock of their own, the real program with rooms that crash and stop, and nine people who fill two rooms
  (`cargo test -p orbifrag -- --ignored nine_people`).

### 4. The page (built)

All in `client/web/index.html`, and a little in `client/src/web_page.rs`.

- The list is asked for every 5 seconds, not while the tab is hidden, and never once the game starts. A click on a room joins it.
- With a link, the big button says "Join Vesta". If that room is full or gone, the page says so, and the button is "Play online" again.
- The ticket says which room it's for, so the address becomes the link once you play, also after "Play online". Leaving the match takes it away again.
- Whoever opens a link and practices alone first still gets into that room with "Play online" in the game's menu.
- "Try again" goes to the same room, and to any other if it has closed. The page loads again at the same address after an update.
- With `rooms_max = 1` there's no list, and the page is what it was before. Links lead to the only match.
- Tried in Chrome with the real game: links, the list, a room that crashes, a room that's gone, leaving. Not in Firefox or Safari yet.

### 5. Links in the desktop game: paste, type, copy (built)

- `client/src/link.rs` reads what was typed: a link, a website's name or an address. It takes nothing from a link but the website and a room,
  and always asks over HTTPS. Only a website on this computer may do without, so `http://localhost:3003/?room=vesta` works for trying things out.
- Paste a link into the address box, and the button says "Join Vesta". The rooms of that website are listed below it.
- `orbifrag join "https://orbifrag.nyaaa.fun/?room=vesta"` opens the menu and joins from there. So if it doesn't work, the window says why, and not
  a terminal that whoever clicks a link doesn't have.
- Before joining, the game asks the website which version the server has. If it's another one, the menu says so and offers the update, which then
  follows the link.
- "Copy invite link" in the pause menu, in the browser too. There's none for a match someone hosts at home, as it has no website.
- "Try again" goes to the same room, and to any other if that one has closed.
- After joining, the address box keeps the website but not the room, as that may be gone next time.
- The menu asks the website in the address box for its rooms every 5 seconds, or every 30 if it has none, and only while its window is in front.
- The clipboard makes the download at most 0.9 MB bigger on Linux (44.3 MB) and 0.2 MB on Windows (40.4 MB). The browser's stays the same.
- Tried in a real window on Linux (X11), with the real clipboard. Not yet on Windows, on a Mac or with Wayland.

### 6. Links you can click: Windows and Linux (built)

- "Join in the installed game" on the page opens `orbifrag://orbifrag.nyaaa.fun/?room=vesta`. The system then runs `orbifrag open LINK`.
- `client/src/register.rs` tells the system so, at every start, in case the folder moved: in the registry for this user on Windows, and with
  `orbifrag-link.desktop` on Linux. No admin rights. Only downloaded versions do this. "Links on websites" in the settings turns it off and
  takes it back.
- **The game already runs** (`client/src/clicked.rs`): the second one leaves the link in a file for the first one, and quits when it's gone.
  `running.lock` in the settings folder says who's first. If the first one hangs, the second goes on by itself after 15 seconds. Only for
  clicked links, so two copies on one computer still work.
- **Any website can use such a link,** so the game takes nothing from it but a website's name and a room. During a match it asks first,
  and for any other website than ours it always asks, with the name. That website hears nothing from the game before the player agrees.
- The page can't know if the game is installed. After a click it says what to do if nothing happens.
- **Like Zoom:** then the page also offers "Always open links in the game". From then on it does that when a link opens, but not when
  the page is loaded again, and "Join Vesta" stays there for playing in the browser. The browser asks for permission first.
- Not a small web server inside the game that the page talks to. Zoom did that on Macs, and in 2019 it turned out that any website could use it to
  put people into a call.
- Tried on Linux with Chrome, `xdg-open` and `gio`, and with i3: the game comes to the front, or is marked as urgent on another workspace.
  Without a big desktop, `xdg-open` can't start a game from a folder with a space in its name, and `gio` can't with a `%`.
- The Windows version was only tried under Wine, which doesn't look for links in this user's part of the registry, so there it was copied by hand.
  Firefox stays on the page if there's no game. Its question before opening one, real Windows, GNOME, KDE, Wayland and Edge are still to try.

### 7. Links you can click: Macs

A step of its own, because it's the most work and it can't be tried here. A Mac only gives links to a real app (`Orbifrag.app`), and passes them
to the running program instead of the command line. So the download changes from a bare program to an app, with its settings beside it, and so
do `find_folder` and the updater, which has to bring older downloads along. The library for windows, winit, leaves room for this and has an example.
**Doubt: high,** as Apple hasn't checked the app, and macOS treats such apps differently. Until then, Macs paste the link, and **the rest is released without waiting for this.**

### 8. A server for small computers (built, not measured on a Raspberry Pi)

- A server to download, for ordinary PCs and for ARM, and the Docker image for both. `SERVER.md` says how to use them. Both are made on an ordinary PC, and need no
  slow emulator.
- `status` says how long ticks take, on average, in the slowest 1% and at most. The log has a warning when more than 1% take too long
  (`core/src/pace.rs`). On the development PC, a real match of 7 bots and a person takes 1.7 ms on average and 5.5 in the slowest 1%. A Raspberry
  Pi 4 is several times slower, so that many bots may be too much for it.
- The ARM one was tried in an emulator with a real game and 7 bots: it works. How fast it is there says nothing about a real one.
- **The smallest is a Raspberry Pi 4.** Still to measure on a real one: one room with 7 bots and a person, the average and the slowest ticks. Nobody here has one connected,
  so it needs yours, or someone's who tries it.

### 9. The real server

**The ports have to be open before the version with rooms goes live.** Otherwise the second room opens where nobody can reach it. The deploy key can't
change `compose.yml`, so this needs you once:

1. See what the VPS can carry: `nproc`, `free -m`, `docker stats`, and the slowest ticks with 7 bots.
2. Open UDP 5888 to 5895, if the provider has a firewall.
3. Copy the new `compose.yml` and run `docker compose up -d`, which ends the match being played. It also works with the old version.

`deploy.sh` looks for the first room's port, 5888, to see that a new version runs. With `rooms_min = 0` nothing listens there until someone plays, and
every deploy would be taken back. So either keep at least 1 there, or change that check first.

Until that's done, `rooms_max = 1` in `settings/server.toml` on the VPS keeps everything as it is today.

## What only people can tell

- Send the link to someone who has never played. Are they in within a minute, without help?
- Open the page on a phone: does the list read well?
- Click a link on Windows, on Linux and, after step 7, on a Mac.
- Do two people who both press "Play online" end up together?

## Decided

- One room at first and four at most, in the `server.toml` that everyone gets. Five for testing here.
- Rooms change maps by a vote after each match. Players can't open rooms; a new one opens only when the others are full.
- A link shows the whole server, not only its room.
- All five maps are on offer, also on the real server. They can get better later.
- The first map is called Arch, for now.
- Releasing doesn't wait for links you can click on Macs.
- Bots take turns planning, 2 in a tick unless the server says otherwise. The smallest computer for a server is a Raspberry Pi 4.
