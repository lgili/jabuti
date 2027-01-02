#!/usr/bin/env bash
# Builds Jabuti and installs it on the iPhone connected to this Mac, signed with your own
# Apple ID. A free account works; iOS then runs the app for 7 days before it needs this again
# (your data stays). See "Instalar no iPhone" in the README ("Install on your iPhone" in README.en.md).
#
#   scripts/install-iphone.sh
#
# Optional settings:
#   APPLE_DEVELOPMENT_TEAM  your team ID (default: the one on your "Apple Development" certificate)
#   JABUTI_BUNDLE_ID        app identifier (default: jabuti.<team>; one Apple ID can't reuse another's)
#   JABUTI_DEVICE           device name or identifier (default: the only iPhone paired with this Mac)
set -euo pipefail
cd "$(dirname "$0")/.."

fail() { echo "error: $*" >&2; exit 1; }

[[ "$(uname)" == Darwin ]] || fail "building for iPhone needs a Mac with Xcode."
xcrun --find xcodebuild >/dev/null 2>&1 || fail "install Xcode from the App Store and open it once."
command -v pnpm >/dev/null || fail "install pnpm (https://pnpm.io/installation)."
command -v rustup >/dev/null || fail "install Rust (https://rustup.rs)."

team="${APPLE_DEVELOPMENT_TEAM:-}"
if [[ -z "$team" ]]; then
  team=$(security find-certificate -c "Apple Development" -p 2>/dev/null |
    openssl x509 -noout -subject 2>/dev/null |
    sed -n 's/.*OU *= *\([A-Z0-9]\{10\}\).*/\1/p' | head -1 || true)
fi
[[ -n "$team" ]] || fail "no Apple Development certificate. In Xcode → Settings → Accounts, add your Apple ID,
  select it, Manage Certificates → + → Apple Development. Then run this again."
label=$(echo "$team" | tr '[:upper:]' '[:lower:]')
# A part of an identifier can't start with a digit, and many team IDs do.
[[ "$label" == [0-9]* ]] && label="t$label"
bundle="${JABUTI_BUNDLE_ID:-jabuti.$label}"

devices=$(mktemp)
trap 'rm -f "$devices"' EXIT
xcrun devicectl list devices --json-output "$devices" >/dev/null
device=$(python3 - "$devices" "${JABUTI_DEVICE:-}" <<'EOF'
import json, sys
want = sys.argv[2]
phones = [
    d for d in json.load(open(sys.argv[1]))["result"]["devices"]
    if d["hardwareProperties"].get("platform") == "iOS"
    and d["connectionProperties"].get("pairingState") == "paired"
    and (not want or want in (d["identifier"], d["deviceProperties"].get("name")))
]
if len(phones) == 1:
    print(phones[0]["identifier"])
else:
    for d in phones:
        print(f"  {d['deviceProperties'].get('name')}  ({d['identifier']})", file=sys.stderr)
EOF
) || true
[[ -n "$device" ]] || fail "connect the iPhone with a cable, unlock it and tap Trust. With more than
  one iPhone (listed above), pick one: JABUTI_DEVICE=\"name\" $0"

echo "Building Jabuti as $bundle (team $team). The first build takes a few minutes."
rustup target add aarch64-apple-ios >/dev/null
pnpm install --frozen-lockfile
# The build writes the team and identifier into the Xcode project; put it back afterwards.
project=apps/desktop/src-tauri/gen/apple/jabuti-desktop.xcodeproj/project.pbxproj
trap 'rm -f "$devices"; git checkout -- "$project" 2>/dev/null || true' EXIT
(cd apps/desktop && APPLE_DEVELOPMENT_TEAM="$team" pnpm tauri ios build --target aarch64 \
  --export-method debugging --config "{\"identifier\":\"$bundle\"}")

ipa=apps/desktop/src-tauri/gen/apple/build/arm64/Jabuti.ipa
echo "Installing on the iPhone (keep it unlocked)…"
xcrun devicectl device install app --device "$device" "$ipa" ||
  fail "install failed. Unlock the iPhone; on iOS 16+ turn on Settings → Privacy & Security →
  Developer Mode, then run this again."
xcrun devicectl device process launch --device "$device" "$bundle" >/dev/null 2>&1 ||
  echo "Installed. If iOS says \"Untrusted Developer\": Settings → General → VPN & Device Management → trust your Apple ID."
echo "Done: Jabuti is on the iPhone."
