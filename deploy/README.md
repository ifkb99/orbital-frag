# The public server

https://orbifrag.nyaaa.fun runs on the same VPS as duke.nyaaa.fun, in two containers:

```
browser → Cloudflare → tunnel → 127.0.0.1:3003 → web (nginx) ─┬─ the page and the game, compressed
                                                              └─ /ws → server (orbital-frag server --web)
```

Only `web` has a port, and only on the VPS itself. `server` can't be reached from anywhere else.

Every push to `main` (except for `.md` files) runs `.github/workflows/deploy.yml`: it runs the tests, builds
both images, pushes them to ghcr.io, and has the VPS run them with `deploy.sh`. If the new version doesn't
answer, `deploy.sh` puts the previous one back.

**A deploy ends the match that's being played.** Everyone has to reload the page.

## One-time setup

Until this is done, the images still build, but the deploy job fails.

### 1. Deploy files, on the VPS

```sh
mkdir -p ~/orbifrag-deploy && cd ~/orbifrag-deploy
curl -fsSLO https://raw.githubusercontent.com/ifkb99/orbital-frag/main/deploy/compose.yml
curl -fsSLO https://raw.githubusercontent.com/ifkb99/orbital-frag/main/deploy/deploy.sh
chmod +x deploy.sh
ss -ltn | grep 3003      # should print nothing: the port has to be free
```

If 3003 is taken, pick another port in `compose.yml` and in step 3.

### 2. The Actions key, on the VPS

A new key, because duke's can only run duke's script.

```sh
ssh-keygen -t ed25519 -N '' -C github-actions-orbifrag -f ~/.ssh/orbifrag_actions
echo "command=\"$HOME/orbifrag-deploy/deploy.sh\",restrict $(cat ~/.ssh/orbifrag_actions.pub)" >> ~/.ssh/authorized_keys
cat ~/.ssh/orbifrag_actions    # all of it goes into the secret DEPLOY_SSH_KEY of this repository
rm ~/.ssh/orbifrag_actions     # once the secret is saved
```

The secret: github.com/ifkb99/orbital-frag → Settings → Secrets and variables → Actions.

### 3. The address, on the VPS

Add this to `/etc/cloudflared/config.yml`, above the last `- service:` line:

```yaml
  - hostname: orbifrag.nyaaa.fun
    service: http://127.0.0.1:3003
```

Then create the DNS record and load the new config. `cloudflared tunnel list` shows the tunnel's name.

```sh
cloudflared tunnel route dns <TUNNEL_NAME> orbifrag.nyaaa.fun
sudo systemctl restart cloudflared    # the other sites on the tunnel blink for a moment
```

### 4. First deploy

1. Actions → Deploy → Run workflow (or push to main). Wait for both **image** jobs to finish.
2. Make the images public, so that the VPS can fetch them without logging in: github.com/ifkb99 → Packages →
   orbital-frag → Package settings → Change visibility → Public.
3. Re-run the **deploy** job.

## Day to day

- **Change the settings** (gravity, weapons, ...): edit `server.toml`, commit, push.
- **Look at the logs**: `cd ~/orbifrag-deploy && docker compose logs -f server`
- **Roll back**: Actions → the Deploy run of the commit you want → re-run the **deploy** job. Or on the VPS:
  `~/orbifrag-deploy/deploy.sh <commit sha>`, with all 64 characters (`git rev-parse HEAD`).
- **After `deploy.sh` or `compose.yml` change here**: fetch them again as in step 1. The Actions key can run
  the script but not replace it.

## Trying it without the VPS

`docker compose up --build` in the repository's main folder, then open http://localhost:3003.
