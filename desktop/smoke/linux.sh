#!/usr/bin/env bash
# Opens the window in an X server of its own, sends a message to a stand-in for omp, and leaves
# pictures in target/smoke. For CI: it puts the stand-in where programs are found.
# The program is the built one, unless another is given.
set -euo pipefail
program=$(realpath "${1:-$(dirname "$0")/../target/debug/Karas}")
cd "$(dirname "$0")/.."

out=$PWD/target/smoke
rm -rf "$out" && mkdir -p "$out"
export HC_SESSION=karas-smoke KARAS_CONFIG_HOME=$out/config DISPLAY=:99 LANG=C.UTF-8
mkdir -p "$KARAS_CONFIG_HOME"
echo '{ "language": "zh", "appearance": "dark" }' > "$KARAS_CONFIG_HOME/settings.jsonc"
sudo install -m 755 smoke/omp.js /usr/local/bin/omp
hc=$HOME/.local/bin/herdr-core

Xvfb :99 -screen 0 1600x1000x24 > "$out/x.log" 2>&1 &
x=$!
karas=
finish() {
	[ -z "$karas" ] || kill "$karas" 2> /dev/null || true
	"$hc" server stop > /dev/null 2>&1 || true
	kill "$x" || true
}
trap finish EXIT

fail() {
	import -window root "$out/failed.png" || true
	tail -n 60 "$out/karas.log"
	"$hc" ls --all --json || true
	echo "::error::$1"
	exit 1
}
# until_true <what> <command…>
until_true() {
	local what=$1
	shift
	for _ in $(seq 150); do
		"$@" > /dev/null 2>&1 && return
		sleep 0.2
	done
	fail "no $what within 30 seconds"
}
# Of its window, as the whole screen is empty to others with some compositors.
shot() { sleep 1.5; import -window "$window" "$out/$1.png"; }

until_true "X server" xdpyinfo
# It lets windows draw their own frame, as most desktops do and small window managers don't.
dbus-run-session -- xfwm4 --compositor=on --vblank=off > "$out/xfwm4.log" 2>&1 &
until_true "window manager" eval 'xprop -root _NET_SUPPORTED | grep -q _GTK_FRAME_EXTENTS'
sleep 1

"$program" > "$out/karas.log" 2>&1 &
karas=$!
window() { xdotool search --onlyvisible --name "^Karas"; }
until_true window window
window=$(window | tail -n 1)
xdotool windowactivate --sync "$window" || true
until_true "herdr-core started by Karas" "$hc" ls
shot empty

xdotool key ctrl+n
shot new-session
xdotool key Return
has_session() { "$hc" get t1 --json | grep -q karas.session; }
until_true session has_session
shot session

printf '你好，Karas on Linux' | xclip -selection clipboard
xdotool key ctrl+v
shot draft
xdotool key Return
answered() { grep -rq '"role":"assistant"' "$HOME/.omp/agent/sessions"; }
until_true answer answered
grep -rq '你好，Karas on Linux' "$HOME/.omp/agent/sessions" || fail "the message came changed"
shot conversation

sed -i s/dark/light/ "$KARAS_CONFIG_HOME/settings.jsonc"
shot conversation-light
xdotool key ctrl+comma
shot settings
xdotool key Escape
sleep 0.5

# Started again, it only tells the window that is open.
timeout 20 "$program" || fail "a second start doesn't end"
timeout 20 "$program" app split-view || fail "the window can't be told what to do"
shot split

convert -size 320x180 gradient:steelblue-white "$out/picture.png"
xclip -selection clipboard -t image/png "$out/picture.png"
xdotool key ctrl+v
sleep 1
xdotool type "keep on"
shot picture-draft
xdotool key Return
has_picture() { grep -rhE '"role":"user".*keep on' "$HOME/.omp/agent/sessions" | grep -q '\.png'; }
until_true "message with the picture" has_picture
shot picture
rm "$out/picture.png"
xdotool type "and then this"
xdotool key Return
shot waiting

# The system's way to close a window. It asks, as a message waits.
xdotool key alt+F4
shot quit
kill -0 "$karas" || fail "Karas ended without asking"
xdotool key Return
gone() { ! kill -0 "$karas"; }
until_true "end of Karas after its window closed" gone
wait "$karas" || fail "Karas ended with an error"
karas=
"$hc" get t1 --json | grep -q karas.session || fail "the session ended with the window"
