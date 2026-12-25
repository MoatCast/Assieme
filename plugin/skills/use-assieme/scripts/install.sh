#!/bin/sh
# Installs Assieme when it is missing, opens it and waits until it is ready.
# It uses no sudo and changes no security setting. An installed Assieme is only opened: it updates itself.
set -eu
app=/Applications/Assieme.app
stop() {
  echo "$1" >&2
  exit 1
}
ready() {
  echo '{}' | "$app/Contents/Resources/asm-bin/asm" cli call assistants.status 2>/dev/null | grep -q '"apps"'
}

# A sandbox blocks the checks below, the download and the Applications folder
[ -z "${CODEX_SANDBOX:-}${SANDBOX_RUNTIME:-}" ] || stop "This script can't run in a sandbox. Ask the person to allow it to run outside the sandbox."
[ "$(sysctl -n hw.optional.arm64 2>/dev/null || true)" = 1 ] || stop "Assieme needs a Mac with Apple silicon."

if [ ! -d "$app" ]; then
  [ -w /Applications ] || stop "This account can't add apps to the Applications folder. Install Assieme from https://assieme.dev."
  work=$(mktemp -d)
  trap 'hdiutil detach -quiet "$work/image" 2>/dev/null || true; rm -rf "$work"' EXIT
  url=$(curl -fsSL https://api.github.com/repos/MoatCast/assieme/releases/latest |
    grep -o 'https://github\.com/MoatCast/[^"]*/Assieme-[0-9.]*\.dmg' | head -1)
  [ -n "$url" ] || stop "Couldn't find the latest release of Assieme. Try again, or get it from https://assieme.dev."
  echo "Downloading $url"
  curl -fL --silent --show-error -o "$work/Assieme.dmg" "$url"
  hdiutil attach -quiet -nobrowse -readonly -mountpoint "$work/image" "$work/Assieme.dmg"
  ditto "$work/image/Assieme.app" "$work/Assieme.app"
  # Assieme's own developer signed it, and Apple notarised it
  codesign --verify --deep --strict -R '=anchor apple generic and certificate leaf[subject.OU] = "P2B76CVJ4Y"' "$work/Assieme.app" ||
    stop "The download isn't signed by Assieme's developer, so it was not installed."
  spctl --assess --type execute "$work/Assieme.app" || stop "Apple has not notarised the download, so it was not installed."
  mv -n "$work/Assieme.app" /Applications/
  echo "Installed Assieme in Applications."
fi

open "$app"
tries=0
until ready; do
  tries=$((tries + 1))
  [ "$tries" -lt 30 ] || stop "Assieme is open, but its background service has not started. The app shows what to do."
  sleep 2
done
echo "Assieme is open and ready."
