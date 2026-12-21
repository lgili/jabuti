# syntax=docker/dockerfile:1
# jabuti-server image. Build from the repository root:
#   docker build -f apps/server/Dockerfile -t jabuti-server .

# 1. The UI: the desktop build (the shell crate embeds it) and the server build (served).
FROM node:24-bookworm-slim AS ui
WORKDIR /src
RUN corepack enable
COPY package.json pnpm-lock.yaml pnpm-workspace.yaml ./
COPY apps/desktop/package.json apps/desktop/
RUN pnpm install --frozen-lockfile
COPY apps/desktop apps/desktop
RUN pnpm --dir apps/desktop build && pnpm --dir apps/desktop build:server

# 2. The server, without the window (WebKit). Tauri's build still looks for its headers.
FROM rust:1-bookworm AS build
RUN apt-get update \
 && apt-get install -y --no-install-recommends libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev libdbus-1-dev \
 && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY . .
COPY --from=ui /src/apps/desktop/dist apps/desktop/dist
# The downloaded crates and the compiled ones stay between builds (BuildKit caches): a change
# recompiles only what it touches.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --locked --profile server -p jabuti-server \
 && cp target/server/jabuti-server /jabuti-server

# 3. Sign-in: Ory Kratos (passwords, authenticator app codes, invitations), its official
#    SQLite build, checked against the release's checksum.
FROM debian:bookworm-slim AS kratos
ARG KRATOS_VERSION=26.2.0
ARG KRATOS_SHA256=c80113f2c861b2fbd80290697d1380000111e297716018617423cca7f2e7e668
RUN apt-get update \
 && apt-get install -y --no-install-recommends curl ca-certificates \
 && rm -rf /var/lib/apt/lists/*
WORKDIR /kratos
RUN curl -fsSLo kratos.tar.gz "https://github.com/ory/kratos/releases/download/v${KRATOS_VERSION}/kratos_${KRATOS_VERSION}-linux_sqlite_64bit.tar.gz" \
 && echo "${KRATOS_SHA256}  kratos.tar.gz" | sha256sum -c - \
 && tar -xzf kratos.tar.gz kratos

# 4. The shared libraries the server links (GTK, which Tauri always links on Linux though
#    the server never opens a window, and D-Bus), and only those: listed by `ldd`.
FROM debian:bookworm-slim AS libs
RUN apt-get update \
 && apt-get install -y --no-install-recommends libgtk-3-0 libdbus-1-3 \
 && rm -rf /var/lib/apt/lists/*
COPY --from=build /jabuti-server /jabuti-server
RUN mkdir -p /libs /data \
 && ldd /jabuti-server | awk '$3 ~ /^\// { print $3 }' | xargs -I{} cp -L {} /libs/ \
 && chown 10001:10001 /data && chmod 700 /data

# 5. What runs: no shell, no package manager, nothing but the server, Kratos, the UI, those
#    libraries and the base (glibc, CA certificates). Same user id (10001) as before, so
#    existing data volumes keep working.
FROM gcr.io/distroless/cc-debian12
COPY --from=libs /libs /usr/local/lib/jabuti
COPY --from=libs --chown=10001:10001 /data /data
COPY --from=build /jabuti-server /usr/local/bin/jabuti-server
COPY --from=kratos /kratos/kratos /usr/local/bin/kratos
COPY --from=ui /src/apps/desktop/dist-server /app/ui
USER 10001:10001
ENV JABUTI_DATA=/data JABUTI_UI=/app/ui JABUTI_LISTEN=0.0.0.0:8080 HOME=/data \
    LD_LIBRARY_PATH=/usr/local/lib/jabuti
VOLUME /data
EXPOSE 8080
HEALTHCHECK --interval=1m --timeout=5s CMD ["/usr/local/bin/jabuti-server", "--healthcheck"]
ENTRYPOINT ["/usr/local/bin/jabuti-server"]
