# syntax=docker/dockerfile:1
# Builds the two images that run on the server (see deploy/README.md):
#   web     nginx, with the browser version of the game
#   server  the game server, without a window
# and runs the tests:
#   tests   not an image to keep. If it builds, they passed.
# and makes the files that people download, with for example
# `docker build --target windows --output target/downloads .`:
#   linux, windows

FROM rust:1.100.1-slim-trixie AS rust
WORKDIR /game
COPY Cargo.toml Cargo.lock ./
COPY .cargo .cargo
# Patched copies of libraries, which Cargo.toml uses in place of the published ones.
COPY vendor vendor
COPY core/Cargo.toml core/
COPY server/Cargo.toml server/
COPY client/Cargo.toml client/
# Empty programs, to build all the libraries first. Docker keeps the result until any of
# these change, so most builds only compile the game itself.
RUN mkdir core/src server/src client/src && touch core/src/lib.rs \
  && echo 'fn main() {}' | tee server/src/main.rs > client/src/main.rs

# ---- The game server ----

FROM rust AS server-build
RUN cargo build --release --locked -p orbifrag-server
COPY map.toml .
COPY maps maps
COPY core core
COPY server server
RUN touch core/src/lib.rs server/src/main.rs \
  && cargo build --release --locked -p orbifrag-server \
  && strip -o /orbifrag-server target/release/orbifrag-server

FROM debian:trixie-slim AS server
COPY --from=server-build /orbifrag-server /usr/local/bin/
RUN useradd --create-home player
USER player
WORKDIR /home/player
COPY server.toml map.toml ./
# The server writes here how browsers can join, and the website shows it to them.
RUN mkdir browsers settings
VOLUME /home/player/browsers
# Settings and a map from outside, over the ones above (SERVER.md). Usually mounted
# read-only from the machine.
VOLUME /home/player/settings
# Two for each room, the second one for browsers. Four rooms, as in server.toml.
EXPOSE 5888-5895/udp
# lightyear reports every input that reaches the server late as an error, in ten long
# lines. Over the internet that's normal, and the game corrects it.
ENV RUST_LOG=lightyear_debug::input=off
# The game saves nothing, and stops on the same signal as Ctrl+C.
STOPSIGNAL SIGINT
CMD ["orbifrag-server"]

# ---- The browser version ----

FROM rust AS web-build
RUN rustup target add wasm32-unknown-unknown
# Has to match Cargo.lock. client/web/build.sh checks that.
RUN cargo install wasm-bindgen-cli --version 0.2.129 --locked
RUN cargo build --profile web --target wasm32-unknown-unknown --locked -p orbifrag
RUN apt-get update && apt-get install -y --no-install-recommends brotli && rm -rf /var/lib/apt/lists/*
COPY map.toml .
COPY maps maps
COPY core core
COPY client client
# Which commit this is, so the game can tell when there's a newer one (client/src/update.rs).
# Only here, just before the game itself is built, so that the engine stays cached.
ARG ORBIFRAG_COMMIT
# nginx sends the .gz and .br files as they are, so they can be compressed as far as possible.
# Brotli makes the game a third smaller than gzip does, and takes a minute.
RUN touch core/src/lib.rs client/src/main.rs && client/web/build.sh && rm client/web/build.sh \
  && echo "$ORBIFRAG_COMMIT" > client/web/version.txt \
  && find client/web -type f -exec gzip -9 -k {} + && brotli -q 11 --lgwin=24 client/web/pkg/*.wasm

FROM nginx:alpine AS web
COPY deploy/nginx.conf /etc/nginx/conf.d/default.conf
COPY --from=web-build /game/client/web /usr/share/nginx/html
EXPOSE 80

# ---- The tests ----

FROM rust AS tests
# The client needs these even if it never opens a window.
RUN apt-get update \
  && apt-get install -y --no-install-recommends g++ make pkg-config libasound2-dev libudev-dev libwayland-dev \
  && rm -rf /var/lib/apt/lists/*
RUN cargo test --release --locked --workspace
COPY . .
# The network tests need a machine to themselves, so they only run while developing.
RUN touch core/src/lib.rs server/src/main.rs client/src/main.rs \
  && cargo test --release --locked --workspace -- --skip net_tests \
  && cargo test --release --locked -p lightyear_transport --lib

# ---- The desktop version, to download ----

# An older Debian, because programs only run on systems at least as new as the one they were
# made on.
FROM rust:1.100.1-slim-bookworm AS linux-build
RUN apt-get update \
  && apt-get install -y --no-install-recommends g++ make pkg-config libasound2-dev libudev-dev libwayland-dev \
  && rm -rf /var/lib/apt/lists/*
WORKDIR /game
COPY --from=rust /game .
RUN cargo build --profile download --locked -p orbifrag
COPY map.toml .
COPY maps maps
COPY core core
COPY client client
# Which commit this is, so the game can tell when there's a newer one (client/src/update.rs).
# Only here, just before the game itself is built, so that the engine stays cached.
ARG ORBIFRAG_COMMIT
RUN touch core/src/lib.rs client/src/main.rs \
  && cargo build --profile download --locked -p orbifrag
COPY server.toml map.toml downloads/HOW_TO_PLAY.txt orbifrag/
RUN cp target/download/orbifrag orbifrag/ && tar -czf /orbifrag-linux.tar.gz orbifrag

FROM scratch AS linux
COPY --from=linux-build /orbifrag-linux.tar.gz /

FROM rust AS windows-build
RUN apt-get update \
  && apt-get install -y --no-install-recommends g++-mingw-w64-x86-64-posix zip \
  && rm -rf /var/lib/apt/lists/* \
  && rustup target add x86_64-pc-windows-gnu
RUN cargo build --profile download --locked -p orbifrag --target x86_64-pc-windows-gnu
COPY map.toml .
COPY maps maps
COPY core core
COPY client client
# Which commit this is, so the game can tell when there's a newer one (client/src/update.rs).
# Only here, just before the game itself is built, so that the engine stays cached.
ARG ORBIFRAG_COMMIT
RUN touch core/src/lib.rs client/src/main.rs \
  && cargo build --profile download --locked -p orbifrag --target x86_64-pc-windows-gnu
COPY server.toml map.toml downloads/HOW_TO_PLAY.txt orbifrag/
# Notepad used to need these line ends, and it's still the usual way to open them.
RUN sed -i 's/$/\r/' orbifrag/server.toml orbifrag/map.toml orbifrag/HOW_TO_PLAY.txt \
  && cp target/x86_64-pc-windows-gnu/download/orbifrag.exe orbifrag/ \
  && zip -qr /orbifrag-windows.zip orbifrag

FROM scratch AS windows
COPY --from=windows-build /orbifrag-windows.zip /
