# syntax=docker/dockerfile:1
# Builds the two images that run on the server (see deploy/README.md):
#   web     nginx, with the browser version of the game, for playing alone
#   server  the game server, without a window

FROM rust:1.100.1-slim-trixie AS rust
WORKDIR /game
COPY Cargo.toml Cargo.lock ./
COPY .cargo .cargo
# An empty program, to build all the libraries first. Docker keeps the result until
# any of these change, so most builds only compile the game itself.
RUN mkdir src && echo 'fn main() {}' > src/main.rs

# ---- The game server ----

FROM rust AS server-build
RUN apt-get update \
  && apt-get install -y --no-install-recommends g++ make pkg-config libudev-dev libwayland-dev \
  && rm -rf /var/lib/apt/lists/*
RUN cargo test --release --locked && cargo build --release --locked
COPY . .
# The network tests need a machine to themselves, so they only run while developing.
RUN touch src/main.rs \
  && cargo test --release --locked -- --skip net_tests \
  && cargo build --release --locked \
  && strip -o /orbital-frag target/release/orbital-frag

FROM debian:trixie-slim AS server
# The windowless server never uses these two, but doesn't start without them either.
RUN apt-get update \
  && apt-get install -y --no-install-recommends libudev1 libwayland-client0 \
  && rm -rf /var/lib/apt/lists/*
COPY --from=server-build /orbital-frag /usr/local/bin/
RUN useradd --create-home player
USER player
WORKDIR /home/player
COPY server.toml .
EXPOSE 5888/udp
# lightyear reports every input that reaches the server late as an error, in ten long
# lines. Over the internet that's normal, and the game corrects it.
ENV RUST_LOG=lightyear_debug::input=off
# The game saves nothing, and stops on the same signal as Ctrl+C.
STOPSIGNAL SIGINT
CMD ["orbital-frag", "server"]

# ---- The browser version ----

FROM rust AS web-build
RUN rustup target add wasm32-unknown-unknown
# Has to match Cargo.lock. web/build.sh checks that.
RUN cargo install wasm-bindgen-cli --version 0.2.129 --locked
RUN cargo build --profile web --target wasm32-unknown-unknown --locked
COPY . .
# nginx sends the .gz files as they are, so they can be compressed as far as possible.
RUN touch src/main.rs && web/build.sh && rm web/build.sh \
  && find web -type f -exec gzip -9 -k {} +

FROM nginx:alpine AS web
COPY deploy/nginx.conf /etc/nginx/conf.d/default.conf
COPY --from=web-build /game/web /usr/share/nginx/html
EXPOSE 80
