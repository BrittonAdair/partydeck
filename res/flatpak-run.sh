#!/bin/sh
# Runs a Flatpak app so that several copies can be open at once, one per player.
# usage: flatpak-run.sh PLAYER APP_ID [ARGS...]
#
# Apps like Sober (Roblox) refuse to open twice because the copies find each other through
# local network ports and shared runtime files. So each copy gets its own:
#   - home folder: PartyDeck sets HOME, and Flatpak keeps sign-ins and settings there
#   - runtime folder, with links to the real sound and desktop services
#   - network, connected to the internet by pasta. The clock and shared memory are separate too.
# The idea comes from Cellar (https://github.com/ArcticTweaK/Cellar).

player=$1
app=$2
shift 2

for tool in flatpak unshare pasta; do
    if ! command -v "$tool" >/dev/null; then
        echo "[partydeck] $tool is missing, can't start $app" >&2
        exit 1
    fi
done

real=${XDG_RUNTIME_DIR:-/run/user/$(id -u)}
own=$real/partydeck/player-$player
mkdir -p "$own" && chmod 700 "$own" || exit 1
for service in bus .flatpak doc pulse pipewire-0; do
    [ -e "$real/$service" ] && ln -sfn "$real/$service" "$own/$service"
done
export DBUS_SESSION_BUS_ADDRESS="${DBUS_SESSION_BUS_ADDRESS:-unix:path=$real/bus}"
export XDG_RUNTIME_DIR="$own"
# Draw in this player's Gamescope, not straight onto the desktop
unset WAYLAND_DISPLAY
# Steam's overlay and libraries don't exist inside the Flatpak
unset LD_PRELOAD LD_LIBRARY_PATH

ready=$own/ready
rm -f "$ready" "$ready.online"

# Keep this process id namespace: Flatpak's helper services look the app up by process id
unshare --user --map-user="$(id -u)" --map-group="$(id -g)" --net --ipc --time --fork --kill-child \
    sh -c 'echo $$ > "$0.tmp" && mv "$0.tmp" "$0"
           while [ ! -e "$0.online" ]; do sleep 0.05; done
           exec "$@"' \
    "$ready" flatpak run --device=input "$app" "$@" &
child=$!
trap 'kill "$child" 2>/dev/null' TERM INT HUP

while [ ! -s "$ready" ]; do
    kill -0 "$child" 2>/dev/null || { echo "[partydeck] couldn't isolate $app" >&2; exit 1; }
    sleep 0.05
done
# Goes to the background once connected, and quits by itself when the app's network is gone
if ! pasta --config-net -t none -u none -T none -U none --no-map-gw -q "$(cat "$ready")"; then
    echo "[partydeck] couldn't connect $app to the internet" >&2
    kill "$child"
    exit 1
fi
touch "$ready.online"
wait "$child"
