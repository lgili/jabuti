# Jabuti on your own server: the web UI plus the server that runs its commands.
#   docker build -t jabuti . && docker run -p 8080:8080 -v jabuti:/data -e JABUTI_PASSWORD=... jabuti

FROM node:24-bookworm-slim AS web
WORKDIR /src
RUN corepack enable
COPY package.json pnpm-lock.yaml pnpm-workspace.yaml ./
COPY apps/desktop/package.json apps/desktop/
RUN pnpm install --frozen-lockfile
COPY apps/desktop apps/desktop
RUN pnpm --filter @jabuti/desktop build:web

FROM rust:1-bookworm AS build
# The commands live in the desktop crate, which links Tauri's system libraries even with no window.
RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libdbus-1-dev \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates crates
COPY apps/desktop/src-tauri apps/desktop/src-tauri
# The desktop crate embeds `dist/` when it is built as an app; the server serves its own UI.
RUN mkdir -p apps/desktop/dist \
    && cargo build --release --locked -p jabuti-server

FROM debian:bookworm-slim
# Only what the binary links (`ldd`): GTK, which Tauri needs even with no window, and D-Bus.
RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        libgtk-3-0 libdbus-1-3 ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --home-dir /data --shell /usr/sbin/nologin jabuti \
    && install -d -o jabuti -g jabuti -m 700 /data
COPY --from=build /src/target/release/jabuti-server /usr/local/bin/jabuti-server
COPY --from=web /src/apps/desktop/dist-web /app/web
USER jabuti
VOLUME /data
# 8080: the web UI. 47375: the phone app's sync, when JABUTI_SYNC_HOST is set.
EXPOSE 8080 47375
ENTRYPOINT ["jabuti-server"]
