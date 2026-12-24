# Maps: what makes them good, and what that means for us

Research for two more maps and a map vote, from 21 December 2026.

**Decided:** the two maps are **Leviathan** (D) and **Slingshot** (E). Each has a design on one page:
`maps/leviathan.html` and `maps/slingshot.html`. Both get small side areas with health, but the armor and
upgrades are on the main parts, to keep people there. Shoal (A) and Two Worlds (B) are sketched too, to try.

**Built on 22 December:** all four are in the game, with Arch, the map from before, and players vote for the next one
after each match (`core/src/vote.rs`).

How sure each part is: **read** means the page itself was read. **Summary** means it was only
described in search results or by someone else. Everything under "For Orbifrag", all the numbers in
"Our geometry", and the ideas are our own conclusions.

## What makes a level interesting

- **One idea each.** Jennell Jaquays on Quake 3: "Each of the maps was designed to introduce some
  feature, or at least [promote] a different visual or play style." The Longest Yard was "an idea to use
  jump pads and throw people around". (read, [1])
- **Something to master.** "If you can master a map, you become a better player." (Jaquays, read, [1])
- **No dead ends, and always another way.** Kynan Pearson, who led Halo 4's multiplayer levels: "make sure
  that there's three entrances to any one area that you could defend", and no parts "that go
  unutilized". (read, [2])
- **Things worth having pull people together.** Power weapons "exert a gravitational pull". (read, [2])
- **Few big prizes, far enough apart that holding them all is work.** In Quake's DM6, the fight is about the
  red armor. It's back every 20 s, and you should be there 4 or 5 s early. Whoever is behind shouldn't
  attack, but wait for the big health pack or steal the armor. (read, [3])
- **Loops.** DM6 is "a large figure of eight". It's small enough to rush and has little enough armor
  to reward patience, so both ways of playing work. (read, [4])
- **Fights find you, with a breath in between.** Distances are chosen so that the time to the next fight
  is "enough to give you a breather between dying", without "hunting through the map". (read, [2])
- **You know where you are.** Appearing somewhere is disorienting, and landmarks fix it. (read, [2])
- **Sound gives you away.** Taking something tells the other where you are. (read, [3])
- **No prize that one person can lock up.** Quake's DM5 has its rocket launcher behind a door with a button,
  which a camper can control. (read, [5])

## Closest to our game

- **The Longest Yard.** Three islands in space, "no hiding spots", which rewards going at people and good
  aim. (read, [1]) Also one of the most loved *and* most hated maps in Quake 3. (summary, [6])
- **Shattered Horizon,** a shooter without gravity. One map, Moondust, has "an obvious floor", so you always
  know which way is which. Another, the ISS, is "completely open and has no plane". (read, [7])
  Its ISS also has a shaft down the middle: the quickest way through, but bright and full of holes, so
  everyone sees you in it. (read, [8])
- **Super Mario Galaxy** used spheres partly because a surface that never ends is hard to get lost on. (summary of
  an interview, [9])
- **Morpheus,** Unreal's low gravity map: three towers with the best things on top. About its
  remake for Unreal Tournament 2004, a fan wiki warns that you're an easy target as soon as you're in
  the air. (summary, [10])

## Our geometry

With `server.toml` as it is. This is what a map can really turn.

| Radius | Throws you off above | Two people lose sight of each other after | Once around, running |
|---|---|---|---|
| 6 m | 13 m/s | 8 m | 5 s |
| 9 m (Pebble) | 16 m/s | 10 m | 7 s |
| 14 m (Small) | 19 m/s | 12 m | 10 s |
| 20 m (Medium) | 23 m/s | 15 m | 15 s |
| 30 m (Big) | 28 m/s | 19 m | 22 s |
| 45 m | 34 m/s | 23 m | 32 s |
| 80 m | 45 m/s | 31 m | 57 s |

Running is 9 m/s, a burst adds 10, a rocket jump 18. So on a 6 m rock one burst while running throws you
off, and on a 45 m one you can hop faster and faster and stay on the ground.

| Gap | Jump, boots off | Jump and burst | Jump and rocket | A rocket needs | The grapple reaches |
|---|---|---|---|---|---|
| 12 m | 1.5 s | 0.7 s | 0.5 s | 0.2 s | across |
| 20 m | 2.5 s | 1.1 s | 0.8 s | 0.4 s | across |
| 30 m | 3.8 s | 1.7 s | 1.2 s | 0.6 s | from a little way out |
| 50 m | 6.2 s | 2.8 s | 1.9 s | 1.0 s | from the middle |
| 80 m | 10 s | 4.4 s | 3.1 s | 1.6 s | only near the ends |

These are straight lines at full speed. The gaps we have are 33 to 94 m, most of them about 50. **No gap
between our asteroids is one that the grapple reaches across.** The floating pieces were meant to help with that,
but bots spend 1% of their time near them.

## For Orbifrag: what carries over

| Principle | Here? | What does it in `map.toml` |
|---|---|---|
| One idea, one way to play | Yes | Radius and gap, before anything else |
| Fights find you | Yes. Total surface matters: ours is 21,000 m², as much as one asteroid of 41 m | Number and size of asteroids |
| Big prizes far apart | Yes, but a prize out in the open is already guarded by everyone who can see it | `armor`, `pak_charge`, `pak_refill` |
| Loops | Every asteroid is one already. What needs designing is the loop *between* them | Who is within reach of whom |
| Three entrances | Free: you can come from anywhere. The problem is the opposite, being shot from anywhere | Cover, and the horizon |
| Rooms, corridors, choke points | No. Nothing has an inside, and down is the nearest asteroid | The nearest things: a narrow gap, an arch |
| High ground | Yes, and stronger than usual, because height beats the horizon | Decks, pillars, small asteroids above big ones |
| Landmarks | Needed more than in most games | One colour and one silhouette for each asteroid |

**Works well for us:** one strong idea made from sizes and distances; prizes that cost you exposure; fights
between ground and air; coming over the horizon or from overhead; big shapes you recognise from anywhere.

**Will struggle:**

- **Insides and corridors.** Down flips halfway between floor and ceiling (25 in `IDEAS.md`).
- **Big empty gaps.** Beyond 50 m you drift for seconds in a straight line. That's a target, not a route.
- **Structures as the main idea.** In the bot report, going from 23 to 63 of them changed little. That's
  weak evidence, since bots don't use cover.
- **Asteroids that nobody needs.** Boulder and Medium get 3 to 10% of the bots' time, and half the deaths are
  on Big. Everything has to be on the way to something.
- **Moving parts.** Everything solid is fixed. Orbiting asteroids would be a project of their own.

**What we don't know.** Bots hardly grapple, never rocket jump on purpose and ignore cover, so they can test
whether people meet, but not whether an idea is fun. In the logs on this computer there's one finished
match with a person in it. They moved faster than the bots (14 m/s against 10 or 11), rocket jumped
7 times, hooked twice, and used only rockets. One match proves nothing, but the two hooks fit the gaps above.

## Ideas for the brainstorm

The map we have is a bit of everything. Each of these does one thing on purpose.

| | Idea | Gets people to | Made from | Biggest risk |
|---|---|---|---|---|
| A | **Shoal.** A dense swarm of pebbles. The ground is only something to push off from | Stay in the air, swing from rock to rock, lead their shots | 14 to 18 asteroids of 5 to 9 m, gaps of 12 to 20 m | Down changes all the time, which works against "fast and in control" |
| B | **Two Worlds.** Two big asteroids nearly touching, so the enemy's floor is your ceiling | Attack from overhead, raid the other side, get home alive | Two of about 28 m, 14 m apart, a prize on each far side | Down flips halfway across, as in a corridor |
| C | **The Eye.** A ring of asteroids around an empty middle, with the best things on a tiny rock in it | Gamble: everyone sees whoever goes for it | Six of 12 to 14 m, 20 m apart, and one of 4 m in the centre | The ring becomes a shooting gallery |
| D | **Leviathan.** One huge asteroid, long and flat, with a ring of small rocks around its edge | Fight on one face, climb the ring, drop in from the other face | One of 124 by 76 by 40 m, many structures, 19 rocks of 5 to 7 m | It's the least like a game in space |
| E | **Slingshot.** A big bare one in the middle that you dive past for speed, small ones around it | Plan routes, fight at 40 m/s | One of 30 m without cover, four harbors 110 m away, small rocks | Too hard for new players |
| F | **The Wreck.** A broken station of floating pieces | Fight between walls in open space | `floating` only, around two small asteroids | Down inside it makes no sense yet. Not now |

**A and B were my first suggestion.** A is about flow: it's the map where the grapple finally matters. B is about
control, like DM6: two prizes, two sides, and a decision every time you leave yours. B needs what only this game has:
two floors facing each other, each with its own down.

In B, a jump with one burst from open ground falls back 0.7 m short of halfway with the boots on. With them off you're
across in 0.7 s, or from the roof of a dock either way. Tried in the simulation. So the boots are a decision, but the
margin is small, and the gap is the number to tune. And down flips in the air here,
not while you walk, which happens on our map too, only not so close to the ground.

C is the one to swap in if either fails its first test. Its prize in the middle could also be tried within A.

**A sun** close to the map, with dark sides on the asteroids (4 in `IDEAS.md`), is a look and a landmark for any of these.
It fits D best, where the dark side is a place, and B, where it could light only one of the two worlds.

## The sketches

`maps/leviathan.toml`, `slingshot.toml`, `shoal.toml` and `two_worlds.toml`. In the project's folder, also during a match
that you host or practise in:

```sh
mkdir -p settings && cp maps/shoal.toml settings/map.toml   # the map changes within a second
rm settings/map.toml                                        # back to the usual one
```

Four matches of four middle bots on each, all with `cover` 2 and today's settings:

| | Our map | Leviathan | Slingshot | Shoal | Two Worlds |
|---|---|---|---|---|---|
| Someone in view | 86% | 65% | 82% | 89% | 63% |
| Kills a minute | 8.2 | 8.5 | 4.8 | 9.3 | 7.2 |
| Kills by machine gun (now the revolver) | 54% | 36% | 79% | 42% | 32% |

Four matches are few. The same map gave 7.8 and 8.2 kills a minute, and 50% and 54%, after a change that only rounded
numbers differently. So only big differences mean anything.

No crashes, and nobody lost in space. What building them taught:

- **The Giant has to be small for its gaps.** At 35 m with 55 m gaps, a jump and a burst can't get past it: you land.
  The first Slingshot had 22 m, 55 m gaps and two harbors. The one now is twice as wide, with four harbors, 30 m and
  110 m gaps. Dives go in at 18 m/s and come out at 41 to 44.
- **When you let go decides where you go.** About 2 s before the closest point: the harbor across, at 32 m/s. 2 s after:
  the next one, at 18. 4 s after: home. Each is open for about half a second. (Calculated with the game's rules. The
  dives themselves were also flown in the simulation.)
- **Bigger has a price.** The small Slingshot had 7.8 kills a minute and 60% by machine gun. The big one has 4.8 and 79%.
- **Nothing may lie beside a lane.** Rocks next to the way in became the nearest asteroid, and pulled divers off
  course. Now they're above and below.
- Shoal's upgrades are taken about once every two matches: too far out, on rocks that nobody passes.

## Asteroids that aren't round

Pulling towards **a line instead of a point** is the right idea. An asteroid becomes a line with a thickness, like a
pill. Down is towards the nearest point on the line, and everything after that is today's rule. A round one is a line
without length. So the pull stays smooth and always straight down, and the physics engine has that exact shape.

| Shape | Down is | |
|---|---|---|
| Pill | the nearest point on a line | Simple and exact |
| Long and flat, like a skipping stone | the nearest point on the surface, found in a few steps | Works too: see below. **In the game now, for Leviathan** |
| Bent or branching | the nearest point on several lines | The same rule, but down jumps in the crook, as between two asteroids |
| Potato | only a search over the whole surface | Not now |

**What a pill does to play:** around it, the ground curves away as now. Along it, it doesn't curve at all. So along the spine
there's no horizon and no speed at which you fly off: a runway and a long line of sight. Around the belly there's cover
and a launch pad. One asteroid with two ways to fight.

### Long and flat, for Leviathan

In the game: `stretch = [3.1, 1, 1.9]` on an asteroid in a map file makes it that many times as long along X, Y and Z.
Leviathan is 124 m long, 76 wide and 40 thick, about 19,400 m². `core/src/ground.rs` has all of the maths.

- **Down** is the nearest point of the ground. There's no formula for it, so it takes a few steps, about 60 billionths of
  a second instead of 1. Running and hopping are as fast on it as on a ball.
- **Bumping into it:** the physics engine knows the exact shape. Built from 2,000 flat faces, a check took 26,000 ns
  instead of 30, and the ground was up to 8 cm off.
- **Bots** think 1.5 times as long there: 2.1 ms of the 15.6 that a tick has, with four of them. The worst tick, when
  all of them start at once, took 22 ms (11 on our map). To get to the other face, they
  know to go over the edge.
- **What it does to play:** two broad faces and a sharp rim, all in one asteroid.

| Where | Your feet leave the ground above (calculated) | Two people lose sight of each other after |
|---|---|---|
| On a face, lengthwise | 69 m/s | 48 m |
| On a face, across | 42 m/s | 29 m |
| Over the long edge | 16 m/s | 11 m |
| Over the tips | 13 m/s | 8 m |

So the faces are for running and long shots, the edge is a place to vanish, and there's a second world on the underside.
Tried in the simulation: whoever runs over the edge stays on it. Whoever hops over it at 16 m/s or more sails 3 to 9 m off it,
curls around, and lands on the other face. With the boots on, nobody is lost. The Town is on the sunny face, the Ruins are on the dark one, and the Track goes around the edge between them.

**The ring** makes the map tall. 19 small rocks go around the edge in three waves, up to 20 m over the Town and as far
down under the Ruins. Each is 11 to 18 m off the big one and about 18 m from the next, so the grapple's 25 m always reaches. Only
health is there, so that nobody stays. Bots spend about a fifth of their time off the big one, and
hardly ever go to half of the rocks.

## The vote

Small, because there are 2 to 4 people and a few maps:

- During the 12 s of results, everyone sees all the maps and picks one with a key. Bots don't vote.
- Most votes win. A tie is drawn among the tied ones. That will be common in a 1v1, and it's fair.
- If nobody votes, the next map in the list comes, so a server left alone still changes maps.
- The new map loads when the results end, before the countdown.

Overwatch started out drawing among all the votes, and players complained when the smaller side won. In April 2026 it
moved towards the majority, and in December its developers said that voting left too little variety. (summary, [11] [12])
With three maps the same could happen here. The simplest cure is that the map you just played can't be picked again,
but then two friends who love one map can't stay on it.

**Built**, with all of the game's maps, and as above. Votes show under the scores as they come in, and you can change yours until the end.
A vote leaves with whoever cast it. `map NAME` does the same for admins, right away.

**During a match**, since 24 December: `/rtv` in the chat, as people know it from Counter-Strike ("rock the vote"). Once half of the people
have typed it, there's a vote of 20 s while everyone plays on, with `/1` and so on, because the number keys are for the
weapons. The map that's on is one of the choices, and means to stay.
Leaving takes more than half of everyone who's there, whichever other maps they voted for, so whoever doesn't vote is for
staying. Then the one of those with the most votes comes, and a tie is drawn. In a 1v1, either can ask, but both have to want it. Nobody can ask
again for a minute.

## Duels

From 24 December 2026. Someone who tried the game asked for a map for one against one, where both gravity and aim matter.

| | Idea | Aim | Gravity |
|---|---|---|---|
| **Hourglass** | Two asteroids, of 16 and 12 m, with 21 m in between. The armor is at the far end of one, all the health on the other | Whoever crosses is seen from both sides | You can't stay where you are: what you need next is always across |
| **Perigee** | A planet of 16 m and three moons of 6 m, 20 m above it. Armor on two moons, health at the poles, where no moon can see you | From up there you see half of the planet, and it sees you | Up to arm, down to heal, and the horizon to hide behind |
| **Spindle** | One long asteroid, 66 by 22 m, and two rocks 19 m beside it. Health at its ends, armor on the rocks | Along it there's a long lane | Around it, the ground drops away: a few steps and you're gone |

What all three have in common: every prize that lasts is across a gap that's too wide for a jump and a burst with the boots
on. Each start is far from the next one, because two who start a match get two in a row.

**How the bots decided.** Two equal bots win half of their matches on any map. So four different ones played, everyone
against everyone, 10 minutes a match: with good or bad aim, and letting go of the ground when it helps or never. *Aim* is
the share of the kills that the better aim got with everything else the same, and *gravity* the same for whoever lets go.
50% means that it doesn't matter. The smaller one is the map's score, since both should count. The maps were tried out and changed
before, in about 170 other matches that don't count here.

| | Hourglass | **Perigee** | Spindle | Arch | Two Worlds |
|---|---|---|---|---|---|
| Aim | 61% | 63% | 59% | 60% | 60% |
| Gravity | 58% | 61% | 61% | 45% | 54% |
| Good aim with boots on, against bad aim that flies | 50% | 50% | 50% | 62% | 55% |
| Until you see the other after appearing (median) | 4.2 s | 3.0 s | 4.4 s | 1.8 s | 8.4 s |
| Kills a minute | 3.1 | 3.3 | 3.1 | 2.8 | 2.2 |
| Matches | 120 | 220 | 220 | 120 | 120 |

Aim and gravity can be off by 2 to 4 points, by chance alone. So by that score **the three are about equal**, and all of them are
better for a duel than Arch. Perigee was a little ahead, and it's in the game because you meet soonest there. That last part wasn't
a rule from before. It played a second round with Spindle, when the two were closest.

Hourglass and Spindle played all of their matches twice: after the first time, a test found a start inside a wall and some
too close together. Only the second time counts here.

What it taught:

- **On Arch, flying loses duels.** The gaps are about 50 m, and whoever crosses one is an easy target. It pays to stay and wait.
- **The gap makes gravity matter.** On Perigee with moons 13 m up, whoever let go of the ground got 42% of the kills. With
  20 m it was about 60%. (The first from 3 matches.)
- **Not too much ground.** With a planet of 22 m, it took them 9 s to see each other.

**What it can't say:** whether it's fun. The bots aren't people: they don't time the armor, hardly use the grapple, and half of the kills were
within 8 m, about half with the shotgun. And the ones who fly here were better at it than those in the game, who drift in plain
sight.

To play it again, also with a map of your own in `maps/`: `core/src/bots/duels.rs`.

**Next to the other maps.** With the usual four players, most of them bots, a duel map is a crowd. So a map can say for how
many it is (`players = 2`). Bots make room until there are only that many, and come back on the next map. When three or
more people are there, it isn't in the vote. Bots that someone added in the menu stay, so there they count like people. Whoever joins
during a duel plays along, and the next vote is without the duel maps.

## To decide

Decided: Leviathan and Slingshot; maps don't change settings, for now; and the vote can pick the same map again.

1. **Is the ring too good for snipers?** Only playing it says. If so, the waves get lower.
2. **Weapons as prizes?** Everyone starts with all three now, so the only prizes are health, armor and the two pak upgrades.
   Weapon pickups (8 in `IDEAS.md`) would pull harder, but change every map. Both designs do without them.
3. **Two players or four?** With two, Leviathan may be too big. Only playing it says.

## Sources

Not read, because the pages didn't load: Hullett and Whitehead's paper on patterns in shooter levels, PC Gamer's
history of Halo 2's maps, Valve's page on deathmatch maps, and the page on Morpheus itself. They'd be worth another try.

1. [Rocket Jump, chapter 15, Shacknews](https://shacknews.com/article/101156/rocket-jump-quake-and-the-golden-age-of-first-person-shooters?page=16)
2. [Deathmatch Map Design: The Architecture of Flow, Game Developer](https://www.gamedeveloper.com/design/deathmatch-map-design-the-architecture-of-flow)
3. [Thresh's Quake Bible: DM6](https://www.quaketerminus.com/quakebible/maps-dm6.htm), with its pages on sounds and level control
4. [DM6, QuakeWorld wiki](https://www.quakeworld.nu/wiki/DM6). It also says that top players now call it a bad map
5. [Quake: every multiplayer map, ranked, TheGamer](https://www.thegamer.com/quake-every-multiplayer-map-worst-best/)
6. [LvL World's review of a Longest Yard remix](https://lvlworld.com/review/id:2116) and its neighbours
7. [Shattered Horizon interview, bit-tech](https://www.bit-tech.net/reviews/gaming/pc/shattered-horizon-interview/2/)
8. [Shattered Horizon and new horizons for weightless gaming, Game Developer](https://gamedeveloper.com/game-platforms/analysis-i-shattered-horizons-i-and-new-horizons-for-weightless-gaming)
9. [Kottke on an interview with Yoshiaki Koizumi](https://kottke.org/07/11/nice-interview-with-nintendo-game-designer-yoshiaki)
10. [DM-Morpheus, Liandri Archives](https://liandri.beyondunreal.com/DM-Morpheus)
11. [Overwatch forum: map voting logic](https://us.forums.blizzard.com/en/overwatch/t/map-voting-rng-logic/971114)
12. [Overwatch's vote moves towards the majority, PC Gamer](https://www.pcgamer.com/games/fps/get-ready-to-play-overwatchs-most-popular-maps-even-more-in-season-2-as-blizzard-tweaks-the-voting-process-to-prefer-the-majority), and its [patch notes](https://overwatch.blizzard.com/en-gb/news/patch-notes/pc/)
