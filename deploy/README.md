# The public server

Runs on the same VPS as duke.nyaaa.fun, in two containers:

```
desktop game ── UDP 5888 ──────────────────────→ server (orbifrag-server)
browser ─┬ WebTransport, UDP 5889 ─────────────→ the same server, the same match
         └ Cloudflare → tunnel → 127.0.0.1:3003 → web (nginx): the page, and tickets
                                                          └ server, TCP 5890: makes the tickets
```

To join, open https://orbifrag.nyaaa.fun, or run `orbifrag join orbifrag.nyaaa.fun`.

The game's messages go straight to the VPS. Neither nginx's web proxy nor the Cloudflare Tunnel passes on UDP. So
the name only gets the desktop game a ticket (below), which says where the server really is.

Only players with a ticket get in. The server makes a secret key every time it starts, and hands out a ticket for each
connection, with keys for that connection alone, so that nobody on the way can read or change what's sent. Without
tickets, everyone used the key of all zeros. nginx passes `/browsers/token` on to the server's TCP port 5890, which
`compose.yml` doesn't publish, so only nginx can reach it; the tickets reach players over HTTPS. Cloudflare can see
them, as it sees everything on the website. Tickets are free: they don't say who someone is, and anyone can still
take all 8 places. `core/src/tokens.rs` has the details.

WebTransport is encrypted, so the server needs a certificate. It makes its own, and a new one every day if no
browser is connected. Browsers accept it because the page tells them its fingerprint: the server writes that to
`browsers/server.json`, in a volume that nginx can read. The VPS's address comes from `compose.yml`.

Every push to `main` (except for `.md` files) runs `.github/workflows/deploy.yml`: it runs the tests, builds both
images, pushes them to ghcr.io, and if all of that worked, has the VPS run them with `deploy.sh`. If the new version
doesn't answer, `deploy.sh` puts the previous one back. Tests that passed in the pull request don't run again, as long
as the files are exactly the same.

Builds keep what they compiled in the same package on ghcr.io, under the tags `cache-server`, `cache-web`,
`cache-tests`, `cache-linux`, `cache-windows` and `cache-server-downloads`, so the engine is only compiled again when the dependencies
change. Pull requests use and update `cache-tests` too. Deleting those tags in the package settings makes the next
build start from nothing, which is safe.

**A deploy ends the match that's being played.** Everyone has to join again. If something about the messages between
game and server changed, desktop players also need the new version.

After the deploy, the same workflow puts the desktop versions and the server for others to run on GitHub, under the release
`newest`. The page links to them.

## One-time setup

Until this is done, the images still build, but the deploy job fails.

### 1. Deploy files

From this repository's main folder, on your own computer:

```sh
ssh djneko@72.62.114.183 'mkdir -p ~/orbifrag-deploy/settings'
scp deploy/compose.yml deploy/deploy.sh djneko@72.62.114.183:orbifrag-deploy/
```

Then on the VPS:

```sh
chmod +x ~/orbifrag-deploy/deploy.sh
ss -ltun | grep -E ':(3003|588[89]|589[0-5]) '  # should print nothing: the ports have to be free
```

If 3003 is taken, pick another port in `compose.yml` and in step 3.

### 2. The Actions key

A new key, because duke's can only run duke's script. On the VPS:

```sh
ssh-keygen -t ed25519 -N '' -C github-actions-orbifrag -f ~/.ssh/orbifrag_actions
echo "command=\"$HOME/orbifrag-deploy/deploy.sh\",restrict $(cat ~/.ssh/orbifrag_actions.pub)" >> ~/.ssh/authorized_keys
```

On your own computer, save the private half as a secret of this repository:

```sh
ssh djneko@72.62.114.183 cat .ssh/orbifrag_actions | gh secret set DEPLOY_SSH_KEY -R ifkb99/orbital-frag
```

Then on the VPS, `rm ~/.ssh/orbifrag_actions`.

### 3. The address, on the VPS

Add this to `/etc/cloudflared/config.yml`, above the last `- service:` line. (If duke.nyaaa.fun isn't in that
file, the tunnel is managed in Cloudflare's dashboard: add the hostname there instead, and skip the commands below.)

```yaml
  - hostname: orbifrag.nyaaa.fun
    service: http://127.0.0.1:3003
```

Then create the DNS record and load the new config. `cloudflared tunnel list` shows the tunnel's name.

```sh
cloudflared tunnel route dns <TUNNEL_NAME> orbifrag.nyaaa.fun
sudo systemctl restart cloudflared    # the other sites on the tunnel blink for a moment
```

### 4. The game's ports

UDP 5888 to 5895 have to be open to everyone, two for each of four rooms. The second one is for browsers. Docker opens them on the
VPS itself, past `ufw`. If your hosting provider has a firewall of its own, in its control panel, allow them there.


### 5. First deploy

1. Actions → Deploy → Run workflow (or push to main). Wait for both **image** jobs to finish.
2. Make the images public, so that the VPS can fetch them without logging in: github.com/ifkb99 → Packages →
   orbifrag → Package settings → Change visibility → Public.
3. Re-run the **deploy** job.
4. Join from a computer at home, once with `orbifrag join orbifrag.nyaaa.fun` and once in a browser. GitHub can't
   check this part.

## Day to day

- **Change the settings** (gravity, weapons, bots, ...): for good, edit `server.toml`, commit, push. The same goes
  for the map, in `map.toml`. To try something without a deploy, put only the settings you want to change in
  `~/orbifrag-deploy/settings/server.toml` on the VPS, then `docker compose restart server`. Maps of your
  own go into `settings/maps/` there, and are in the next vote without a restart. `compose.yml` mounts that folder read-only, and a deploy leaves it
  alone. [SERVER.md](../SERVER.md) explains every setting.
- **Run the match** (who's there, kick someone, more bots for now, a new match): `cd ~/orbifrag-deploy && docker
  compose exec server orbifrag-server console`, then `help`. [SERVER.md](../SERVER.md#commands) lists the commands.
- **Look at the logs**: `cd ~/orbifrag-deploy && docker compose logs -f server`
- **Record matches**: `record_matches = 1` in `~/orbifrag-deploy/settings/server.toml`, then restart the server. They're in the
  `recordings` volume, which needs the current `compose.yml`. To fetch them, on the VPS: `docker compose cp
  server:/home/player/recordings .`, then copy that folder home and drop it on `tools/matches.html`.
  [SERVER.md](../SERVER.md#recording-matches) says what's in them.
- **Roll back**: Actions → the Deploy run of the commit you want → re-run the **deploy** job. Or on the VPS:
  `~/orbifrag-deploy/deploy.sh <commit sha>`, with all 64 characters (`git rev-parse HEAD`).
- **After `deploy.sh` or `compose.yml` change here**: copy them again as in step 1. The Actions key can run
  the script but not replace it.

## Trying it without the VPS

`docker compose up --build` in the repository's main folder, then open http://localhost:3003, or join with `orbifrag join localhost`.
