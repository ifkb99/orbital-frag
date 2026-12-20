# PLAN
## Mind Dump
- quake-like in asteroid field
- quake like explosion jumping bhopping and gunpowder in space recoil pushback
- have toggleable mag boots that can enable/disable attraction to closest astroid
  - scroll wheel to set certain amount of magnetism?
- grapple hook similar to Just Cause, can grapple to players or asteroid
- jump pak, used to give accell rather than fly
- core game loop idea is zooming around like in quake, toggling on/off mag boots and utilizing physics of momentum/jump pak/grapple hook/guns to enhance the classic game

## MVP
- map with three asteroids
- mag boots, rocket launcher, shotgun
- LAN multiplayer
- 10 minute round and X live deathmatch

## Future
- slow health regen and/or life on kill?
### Players
- mesh/hitbox for players, distinct silhouette for player and colors for teams when relevant
### Weapons
- all but laser weapons are projectile weapons, which affect your physical movement
- some sort of machine gun
- hitscan laser gun
  - must track enemy, damage gets higher as you hold it on them. think of it as you are heating them up over time, brief second off does not reset damage ramp to 0 but they have juist cooled a bit
- instakill melee weapon. might be better if must be at least certain speed relative to other player to kill them, since game is about physics
- switch time 1s
- rocket launcer reloads one rocket at a time 1s apiece
### Maps
- weapon/health/armor pickups
- improve asteroids, not simply round, somewhat sizable, interior and exterior structures
- spend a lot of time thinking about level design, how and when to split up sightlines and movement
- one or more maps should have one or more stars (like our sun) close by lighting the map, providing dark sides of asteroids
### Matches
- ways to win diffetent match types
- scoreboard
- timer
### Sound
- basic enough but clear/informative. maybe a bit crunchy (could be bad need to test)
  - gun sounds
  - hit/death sounds
  - cool sounding announcer voice (you know exactly what I mean)
  - sound for boots powering up/down
    - sound grows louder as you approach asteroid "stronger resonance" with some sort of click/clunk when fully landing
- no more woosh sound if moving quickly
- space metal boomer shooter bgm. kind of empty and droning space atmosphere in the background with a hyped up human spirit energy in the foreground
  - breakcore could be a good influence, it sounds both intense and spaced out at the same time, while not being too distracting
### Title Screen
- training, settings, vs AI (see below), direct connect and server browser
- cool standout "OrbiFrag" title
- level floating in background
### AI
- I wanna train some models for fun to do this. the models should be small enough, and have different levels of difficulty
### Server Browser
- I host some sort of server browser node that people can hit to see what games are up
- people have some way of adding their hosted server to browser
- security concerns?
### Server Host
- use some cloud service to allow people to pay to host a server in their region through me. auto linked into server browser
- ability to host many lobbies on one server, with some sort of load balancer/router to spread people out. should allow queue for people to join friends, or queue in general for any slot
### Profiling
- make game as performant and small as possible. Ideally under 1MB and uses less than 16MB ram (these numbers are very flexible)
### HUD
- some kind of indicator to show which way boots would suck you towards
