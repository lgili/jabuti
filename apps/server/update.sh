#!/bin/sh
# Updates this Jabuti server to the newest version, with a backup first.
#   cd apps/server && ./update.sh
# Steps: get the new version, build its image (the server keeps running meanwhile), stop
# Jabuti for a moment, copy its data volume to backups/, start the new version. If the build
# fails nothing changes; if the new version won't start, the backup and the old image
# (jabuti-server:previous) are there to go back to (see docs/server.md).
set -eu
cd "$(dirname "$0")"
root=../..

echo "1/4 Getting the new version"
git -C "$root" pull --ff-only

echo "2/4 Building it (Jabuti keeps running)"
docker image tag jabuti-server jabuti-server:previous 2>/dev/null || true
docker build -f Dockerfile -t jabuti-server "$root"

echo "3/4 Backing up the data"
mkdir -p backups
# The volume mounted at /data in the jabuti container, whatever the project is called.
volume="$(docker inspect --format '{{range .Mounts}}{{if eq .Destination "/data"}}{{.Name}}{{end}}{{end}}' "$(docker compose ps -aq jabuti)")"
docker compose stop jabuti
stamp="$(date +%Y%m%d-%H%M%S)"
# The databases inside are encrypted already (SQLCipher); keep master_key apart from this.
# Read as root (the volume is Jabuti's own user's), handed to whoever runs this script.
docker run --rm -v "$volume:/data:ro" -v "$PWD/backups:/backups" busybox sh -c \
  "tar -czf /backups/jabuti-$stamp.tar.gz -C /data . && chown $(id -u):$(id -g) /backups/jabuti-$stamp.tar.gz && chmod 600 /backups/jabuti-$stamp.tar.gz"
echo "    backups/jabuti-$stamp.tar.gz"

echo "4/4 Starting the new version"
docker compose up -d
echo "Done. Check: docker compose logs -f jabuti"
