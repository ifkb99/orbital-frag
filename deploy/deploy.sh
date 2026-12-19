#!/bin/sh
# Runs the images that GitHub Actions built:
#   deploy.sh <commit sha>
#
# If the new version doesn't work, the previous one is put back and the script fails.
#
# GitHub Actions calls it over SSH, with a key that can only run this script
# (deploy/README.md). sshd puts the command that was asked for in SSH_ORIGINAL_COMMAND.
# Only its last word is used, and only if it's a commit sha.
set -eu
cd "$(dirname "$0")"

REPO=ghcr.io/ifkb99/orbifrag

if [ -n "${SSH_ORIGINAL_COMMAND:-}" ]; then
  tag=${SSH_ORIGINAL_COMMAND##* }
else
  tag=${1:-}
fi
case "$tag" in
  '' | *[!0-9a-f]*) echo "usage: deploy.sh <commit sha>" >&2; exit 2 ;;
esac
# 64 characters, because this repository uses SHA-256
[ "${#tag}" -eq 64 ] || { echo "not a full commit sha: $tag" >&2; exit 2; }

# Fetch first: if this fails, nothing has changed
TAG=$tag docker compose pull --quiet

previous=
[ ! -f .env ] || previous=$(sed -n 's/^TAG=//p' .env)

# The page answers, and the game server listens on its UDP port (1700 is 5888 in hex).
# Whether browsers can join isn't a reason to go back, so that only gives a warning below.
healthy() {
  for _ in 1 2 3 4 5 6 7 8 9 10; do
    sleep 1
    page=$(docker compose exec -T web curl -s -o /dev/null -m 2 -w '%{http_code}' http://127.0.0.1/ 2>/dev/null || true)
    game=no
    if docker compose exec -T server grep -q ':1700 ' /proc/net/udp 2>/dev/null; then game=yes; fi
    [ "$page $game" != "200 yes" ] || return 0
  done
  echo "the page answers '$page' instead of 200; the game server listens: $game" >&2
  return 1
}

# Writes the version to .env, so that plain `docker compose` commands know it too
run() {
  echo "TAG=$1" > .env
  docker compose up -d --remove-orphans && healthy
}

if run "$tag"; then
  # Drop older versions
  docker images "$REPO" --format '{{.Repository}}:{{.Tag}}' \
    | grep -v -e "-$tag\$" | xargs -r docker rmi >/dev/null 2>&1 || true
  if ! docker compose exec -T web curl -fsS -m 2 -o /dev/null http://127.0.0.1/browsers/server.json; then
    echo "Browsers can't join. Is compose.yml here the same as in the repository?" >&2
  fi
  echo "orbifrag deployed: $tag"
  exit 0
fi

docker compose logs --no-log-prefix --tail 15 >&2 || true
if [ -z "$previous" ]; then
  docker compose down >&2 || true
  rm -f .env
  back="Nothing was running before, so the site is down."
elif run "$previous" >&2; then
  back="The previous version is back up."
else
  back="The previous version did not come back either: the site is down."
fi
echo "orbifrag $tag did not come up. $back" >&2
exit 1
