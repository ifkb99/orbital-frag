# Bots: what other games did, and what that means for us

Research for Phase 12, from 20 December 2026. Nothing here is built yet.

How sure each part is: **read** means I read the source itself. **Summary** means I only saw
it described in search results. Everything under "For Orbifrag" is our own conclusion.

## What people liked

- **That they're there at all.** PC Gamer's editors and forum remember playing Unreal
  Tournament until sunrise after everyone else had left, or for hundreds of hours without
  internet. Several say in the same breath that the bots weren't brilliant. (read, [1])
- **Names and personality.** Counter-Strike's "Bert" and "Toby", Unreal's taunts. Perfect
  Dark's bots had one habit each: the VengeSim always goes for whoever killed it last, the
  PeaceSim only hoards guns. People still name them 20 years later. (read, [1])
- **Using everything the game has,** like a player would. That's what's praised about Evolve,
  and about Halo Infinite, whose bots wait around corners and use the grapple. (read, [1] [2])
- **Choosing how hard it is.** Unreal had eight levels, and could adjust by itself. (read, [3])

## What people hated

- **Superhuman aim and reactions.** Unreal's upper levels dodge without the pause that players
  need, and react instantly to a rocket. The fan wiki calls them "bots that cheat", and at the
  same time "incredibly predictable". (read, [3]) Halo's team wanted to avoid exactly that:
  "you know the bots are cheating; you can tell." (read, [4])
- **Getting stuck.** The team behind UT^2, a bot built to pass for a human, gives getting
  unstuck the highest priority of all, because it's "very bot-like". (read, [5])
- **Bots that pose as people.** PC Gamer calls hiding them behind real-sounding names
  insulting. (read, [6]) Halo's stayed after people joined, and made teams uneven.
  (summary, [7]) Quake Champions took them out of public matches after two months: "You
  asked, we listened". It gives no other reason. (read, [8])

## How they work

**Quake III** (read, its source code [9])
- A list of numbers from 0 to 1 makes a character: reaction time, aim accuracy for each
  weapon, aim *skill*, aggression, self-preservation, revenge, camping, use of the grapple.
- Accuracy and skill are separate. Accuracy is random error. Skill unlocks *ideas*: above 0.4
  it leads its shots, above 0.5 it shoots at corners you may come around, above 0.6 it aims
  rockets at the ground, above 0.8 it works out where you'll land.
- If you reverse direction, it aims worse for a moment. So dodging works on it.
- The view turns with a limited speed and overshoots. That mode is called "over reaction".
- It holds fire for its reaction time after seeing you, and pauses between bursts.
- Below 60 health it backs off.
- The weakest don't move in a fight, the next only go back and forth, then they circle, and the
  best change direction at random.

**Unreal Tournament 2004** (read, but the wiki itself calls its numbers "a bit sketchy" [3])

| Level | Speed | Sees | Turns | Also |
|---|---|---|---|---|
| Novice | 60% | 30° | under 180°/s | stands still in fights, up to 30° off |
| Experienced | 80% | 40° | over 180°/s | strafes |
| Adept | full | 80° | almost 270°/s | dodges, leads its shots |
| Masterful | full | 100° | about 315°/s | combos; "as close as it can get to a real human" |
| Godlike | full | 360°, through walls | half a second to turn around | under 1° off |

**Counter-Strike** (read, in copies that players had edited, so not Valve's numbers [10])
- Aim starts several degrees off when it sees you, and the error shrinks while it tracks you.
  It only corrects every so often. Weaker bots start further off and correct less often.
- Reaction time and the delay before shooting are two separate numbers.
- The view moves like a weight on a spring: stiffness, damping and a top acceleration.

**Left 4 Dead** (read, the slides of a talk [11])
- Bots stand in for people, and players must believe that they're fair: simulated senses,
  simulated aim, reaction times and decisions you can predict.
- Two parts run side by side: one decides and shoots, the other only moves the legs.
- Each decision carries a written reason, which they call invaluable for finding mistakes.
- They follow a path loosely, towards a point further along. An exact path looks robotic.
- Four bots played each other in fast-forward, to find crashes.

**UT^2**, 2011 (read, [5]): a list of behaviors in order of importance, and the first that applies
wins. Accuracy drops with distance and with how much *both* sides are moving. Judges took
players who were *too good* for bots.

## What's new since then

**Learned and written by hand, mixed** (read). This is where shooters have ended up. What differs
is which half is learned.
- **ARC Raiders** (2025): machine learning "is literally only for teaching them to walk and
  navigate". Decisions and attacks are written by people. Players were convinced that the robots
  learn from them. They don't. [14] When physics isn't enough, they cheat a little, where nobody
  notices. [15]
- **MLMove** for Counter-Strike (2024): the other way around. Aim by hand-written rules, movement
  learned from 123 hours of professional matches. It decides only eight times a second, like
  fingers on keys, and costs half a millisecond per tick. People rated it more human than the
  game's own bots and than a careful hand-written one. Their complaints: the hand-written one was
  "too rigid", the game's own "made illogical decisions", and the learned one sometimes jittered
  back and forth. [16]
- **Riot and modl.ai** (2024): learned from 49 hours by 28 players, for a game like Valorant.
  20 experienced players watched videos, and 54% of the time recognized the bot as one. [17]

**Trained only by playing itself.** Rocket League's Nexto got so good that people used it to cheat
in ranked matches. (summary, [18])

**Momentum and no gravity** (read). EA tested Dead Space's zero gravity parts and Battlefield's
helicopters with bots. Inertia "makes scripted control difficult", so they trained the steering
and kept the rest hand-written. Their warnings: whenever the game changes, it almost certainly
has to be trained again, and only use it where rules fail. [19]

**Planning by trying things out** (read). The closest thing to our game is a Stanford paper from
October 2026, on satellites that chase and dodge each other. [20] Before each move, the planner
simulates many possible series of pushes, with the real laws of motion, and follows the best.
What it found:
- When a guard had to stop someone from getting through, planning beat simple steering clearly.
  Simple steering missed whoever was accelerating. Guessing the opponent's next move made the
  difference.
- In a plain chase, the method hardly mattered. Whoever had more fuel won.
- Looking further ahead isn't always better.

The same idea has kept a simulated human on its feet in real time since 2015, with nothing
trained. [21]

**How people really aim** (read). In a 2025 study by NVIDIA and others, professionals moved the
mouse no sooner than amateurs, both after about 0.16 s. Their eyes were 0.04 s faster and their
hands steadier. They hit more, in less time. [22] That was with a single target that they were waiting for, so a real match
takes longer.

## What I didn't find

A shooter that has published bots for boots, pak and grapple on round ground. The pieces exist,
the combination doesn't. Tribes 2 is the nearest relative, and its bots never learned to ski
(summary, [13]). Ordinary bots follow a map of walkable places, and that doesn't work for flying in
any direction (summary, [12]). The chapter on accuracy in Game AI Pro 3 wasn't readable.

## For Orbifrag

**1. Aim by recipe.** Reaction time, then an error that shrinks while it tracks you, then a
view on a spring. The error grows with distance, with both speeds, and when you change course.
That last one matters more here than in Quake: with the boots off you fly in a straight line, so
a bot without it never misses you. With it, the pak and the grapple are how you escape. That's
also the lesson we want it to teach.

**2. Move by planning,** as in the satellite paper. No map of paths. Eight times a second the bot
imagines a few dozen things it could do: run left, jump, let go, pak that way, grapple there, a rocket at the ground, the shotgun the other way. It
works out roughly where each ends up in a second or two, with the game's own formula for the
pull, and takes the best: nearer to the range its weapon likes, behind cover when hurt, never out
of the arena. Three things to copy:
- It guesses where you're going, not just where you are.
- A used pak charge has a price, because whoever has none left loses the chase.
- It stays with its plan unless another is clearly better. Otherwise it jitters.

**Why not train one?** The movement still changes after every playtest, and then training starts
over. Planning uses whatever the settings say at that moment, and works on a changed map too.
EA's problem, inertia, is exactly what a simulation takes care of. Training stays open for later:
it would replace only this part, and everything else here would stay.

**3. Levels unlock ideas,** as in Quake III. Health, damage and speed stay the same for
everyone. They differ more in steadiness than in reaction, as people do. First guesses, to be
tuned by playing:

| | Easy | Middle | Hard |
|---|---|---|---|
| Reaction | 0.5 s | 0.35 s | 0.25 s |
| First aim off by | 12° | 6° | 3° |
| Leads shots | no | in a straight line | along the curve the pull makes |
| Rockets | at you | at you | at the ground by your feet |
| Moves with | running, jumping | also the pak | also grapple and slingshots |
| Looks ahead | half a second | 1 s | 2 s |
| When hurt | keeps fighting | backs off | breaks line of sight and reloads |

The first one that was built is the middle one, with three differences. It follows runners along
the ground, because without that it almost never hit them. It shoots rockets at the ground next to
your feet. And it looks 2.5 s ahead and can use the grapple, as one way of planning has to do for every
level. Its aim starts 5° off and settles at 0.8°. With that, about one in five bullets
hits someone who moves like a bot, and more than half hit someone who stands still.

They fight with the revolver from 10 to 32 m. That was 12 to 45 with the machine gun it replaced: with
fewer bullets, each one has to hit. They also know the sledgehammer. They take it
when they're already closing in at 14 m/s or more, and the Brawler Bot also uses its jump pak to
charge at anyone within 18 m. It gets about one kill in twelve.

**4. It knows what a player could know.** It sees within a field of view and not through
asteroids, hears shots and remembers where you were. Same keys, same cooldowns.

**5. Honest and with a face.** "Bot" is always in the name. One habit each, such as the one that
goes after whoever killed it last. A habit is just a different price on the same choices.

**6. It says why.** In the menu's debug part: what it's doing, the reason, and the paths it's
considering, drawn in the world. "You can tell why it beat you" is part of this phase being done.

**7. Bots only while a person is there.** Otherwise they'd play each other on the server day and
night. One person and one bot are enough for a match. When someone joins, one bot leaves.

### What has to be proven first

Every computer works out every player's movement from the keys they press. A bot has no computer
of its own sending keys. If the host doesn't pass on the bot's keys, everyone sees it jump
around. So before any thinking: one bot on a server that runs, jumps and shoots by a fixed
pattern, and a comparison of how often a player's computer has to correct it and a person.

Details for whoever builds it:
- `apply_inputs` overwrites `PlayerInput` from `ActionState`, so a bot fills in `ActionState`.
- Its input has to go through `rounded()`, like everyone's.
- It thinks once per step, so that it plays the same at 64, 96 and 128 ticks.
- `bots` in `server.toml` changes `Tuning`, so `PROTOCOL` changes.
- `notice_absence` looks for the owner's machine, and a bot has none.

### Order

1. One bot over the network, by a fixed pattern. Measure.
2. Moving by planning, with nobody shooting. Can it get from any asteroid to any other?
3. Aim and fighting at the middle level. **First one to play against.**
4. Easy and hard, names and habits, `bots` in `server.toml`, joining and leaving.
5. Bots against bots in fast-forward: crashes, places they get stuck, weapons that win too often.

## Sources

1. [Which multiplayer shooter had the best bots?](https://www.pcgamer.com/which-multiplayer-shooter-had-the-best-bots/), PC Gamer
2. [Halo Infinite's bots are impressive](https://kotaku.com/halo-infinites-bots-are-impressive-and-making-me-nervo-1847403991), Kotaku
3. [Bot](https://www.unrealarchive.org/wikis/the-liandri-archives/Bot.html), The Liandri Archives
4. [How Halo Infinite's bots became so ruthless](https://gameinformer.com/preview/2021/11/15/how-halo-infinites-bots-became-so-ruthless-and-helped-343-develop-multiplayer), Game Informer
5. [UT^2: Human-like Behavior via Neuroevolution of Combat](https://nn.cs.utexas.edu/downloads/papers/schrum.cig11competition.pdf), 2011
6. [Games that try to sneak bots into multiplayer matches](https://www.pcgamer.com/games/fps/games-that-try-to-sneak-bots-into-multiplayer-matches-are-automatically-trash/), PC Gamer
7. [Halo Infinite's bots are creating unfair teams](https://kotaku.com/halo-infinites-bots-are-currently-creating-unfair-teams-1848281592), Kotaku
8. [Bots removed from matchmaking](https://bethesda.net/en-US/news/bots-removed-from-matchmaking-26-07-2018), Quake Champions
9. Quake III Arena: [ai_dmq3.c](https://github.com/id-Software/Quake-III-Arena/blob/master/code/game/ai_dmq3.c), [ai_main.c](https://github.com/id-Software/Quake-III-Arena/blob/master/code/game/ai_main.c), [chars.h](https://github.com/id-Software/Quake-III-Arena/blob/master/code/game/chars.h)
10. Counter-Strike's BotProfile.db, as edited by players: [one](https://gist.github.com/trueharuu/fe02f66b80181290fcf12cd88a116bdc), [two](https://gist.github.com/Jezternz/5a99a343914fcc3418b5bf5b08e882b8)
11. [The AI Systems of Left 4 Dead](https://cdn.fastly.steamstatic.com/apps/valve/2009/ai_systems_of_l4d_mike_booth.pdf), Michael Booth
12. [Getting off the NavMesh](https://gdcvault.com/play/1022016/), talk by Digital Extremes
13. [Skiing](https://tribes.fandom.com/wiki/Skiing), Tribes Wiki
14. [Arc Raiders' machines aren't actually learning](https://www.pcgamer.com/games/third-person-shooter/congrats-you-played-yourself-arc-raiders-machines-arent-actually-learning-thats-just-the-way-we-author-them/), PC Gamer
15. [Arc Raiders has a hidden "magic" system](https://www.gamesradar.com/games/third-person-shooter/arc-raiders-has-a-hidden-magic-system-youve-never-noticed-it-because-youre-not-supposed-to-but-it-helps-arc-do-their-job/), GamesRadar
16. [Learning to Move Like Professional Counter-Strike Players](https://arxiv.org/abs/2408.13934), 2024
17. [Human-like Bots for Tactical Shooters](https://arxiv.org/abs/2501.00078), 2024
18. [People are using a machine learning bot to cheat in Rocket League](https://www.pcgamer.com/uh-oh-people-are-now-using-a-machine-learning-bot-to-cheat-in-rocket-league), PC Gamer
19. [Challenges of Deploying Reinforcement Learning Agents for Game Testing in AAA Games](https://arxiv.org/abs/2307.11105), EA, 2023
20. [Where Planning Changes the Outcome of Orbital Games](https://arxiv.org/abs/2610.37686), October 2026
21. [Online Control of Simulated Humanoids](https://mediatech.aalto.fi/publications/graphics/C-PBP/preprint.pdf), 2015
22. [Modeling Visually-Guided Aim-and-Shoot Behavior](https://research.nvidia.com/publication/2025-04_modeling-visually-guided-aim-and-shoot-behavior-first-person-shoters), 2025
