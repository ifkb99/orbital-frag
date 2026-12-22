#!/bin/sh
# Builds the game on a Mac with Apple silicon (M1 or newer) and packs it like the other
# downloads: target/orbifrag-macos.tar.gz, with the settings, the map and HOW_TO_PLAY.txt. The
# deploy workflow runs it on GitHub's Macs. Needs Rust and Xcode's command line tools
# (README.md says how).
set -eu
cd "$(dirname "$0")/.."
cargo build --profile download --locked -p orbifrag
rm -rf target/macos
mkdir -p target/macos/orbifrag
cp target/download/orbifrag server.toml map.toml downloads/HOW_TO_PLAY.txt target/macos/orbifrag/
tar -czf target/orbifrag-macos.tar.gz -C target/macos orbifrag
echo "Made target/orbifrag-macos.tar.gz. The game is target/macos/orbifrag/orbifrag."
