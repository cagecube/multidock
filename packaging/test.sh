#!/usr/bin/env bash
# Installs Multidock, starts it, uninstalls it, and checks that account data stays.
# Usage: packaging/test.sh deb|rpm|appimage|dmg <file>
# Changes the computer it runs on, so use it only on a throwaway one.
set -euo pipefail

kind=$1
file=$(realpath "$2")
work=$(mktemp -d)
shots=${SHOTS:-$work}
mkdir -p "$shots"

fail() {
  echo "FAILED: $*" >&2
  exit 1
}

case $kind in
  dmg) data="$HOME/Library/Application Support/multidock" ;;
  *) data="${XDG_DATA_HOME:-$HOME/.local/share}/multidock" ;;
esac
[ ! -e "$data" ] || fail "$data already exists, so this isn't a throwaway computer"

install() {
  case $kind in
    deb) apt-get install --yes "$file" ;;
    rpm) dnf install --assumeyes "$file" ;;
    appimage) cp "$file" "$work/Multidock.AppImage" && chmod +x "$work/Multidock.AppImage" ;;
    dmg)
      hdiutil attach -nobrowse -mountpoint "$work/dmg" "$file"
      cp -R "$work/dmg/Multidock.app" /Applications/
      hdiutil detach "$work/dmg"
      codesign --verify --deep --strict /Applications/Multidock.app
      ;;
  esac
}

uninstall() {
  case $kind in
    deb) apt-get remove --yes multidock ;;
    rpm) dnf remove --assumeyes multidock ;;
    appimage) rm "$work/Multidock.AppImage" ;;
    dmg) rm -r /Applications/Multidock.app ;;
  esac
}

case $kind in
  deb | rpm) app=/usr/bin/multidock-app command=/usr/bin/multidock ;;
  appimage) app=$work/Multidock.AppImage command= ;;
  dmg) app=/Applications/Multidock.app/Contents/MacOS/multidock-app command=${app%-app} ;;
esac

# Starts the app, and checks that its window opens and stays open.
launch() {
  local id window=
  "$app" >"$work/app.log" 2>&1 &
  id=$!
  for _ in $(seq 30); do
    sleep 1
    kill -0 "$id" 2>/dev/null || { cat "$work/app.log" >&2; fail "the app closed by itself"; }
    if [ "$kind" = dmg ]; then
      # Asking for windows needs a permission, so the data folder has to do.
      [ -d "$data" ] && window=yes
    else
      window=$(xdotool search --onlyvisible --name '^Multidock$' || true)
    fi
    [ -z "$window" ] || break
  done
  [ -n "$window" ] || { cat "$work/app.log" >&2; fail "no window opened"; }
  sleep 5
  kill -0 "$id" 2>/dev/null || { cat "$work/app.log" >&2; fail "the app closed by itself"; }
  if [ "$kind" = dmg ]; then
    screencapture -x "$shots/$kind.png" || true
  else
    import -window root "$shots/$kind.png"
    # An empty page has one color. Text has many.
    [ "$(identify -format %k "$shots/$kind.png")" -gt 20 ] || fail "the window is empty"
  fi
  kill "$id"
  wait "$id" || true
}

install
launch
[ -d "$data/accounts" ] || fail "the app made no data folder"
if [ -n "$command" ]; then
  "$command" --version
  "$command" doctor
  "$command" remove-data </dev/null && fail "data was deleted without a question"
  [ -d "$data" ] || fail "data was deleted without a question"
  "$command" remove-data --yes
  [ ! -e "$data" ] || fail "remove-data left $data"
  "$command" list
else
  # The app's own copy of the command, for agents that outlive it.
  "$data/bin/multidock" --version
fi
touch "$data/accounts/kept"

uninstall
[ ! -e "$app" ] || fail "the app is still there"
[ -z "$command" ] || [ ! -e "$command" ] || fail "the command is still there"
[ -e "$data/accounts/kept" ] || fail "uninstalling deleted account data"
echo "PASSED: $kind"
