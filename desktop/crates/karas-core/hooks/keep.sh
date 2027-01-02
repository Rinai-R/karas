# Written by Karas, which replaces it. Stands between a terminal and its agent, so that the agent
# can be quit and started again in the same place: keep.sh <folder> <agent> <arguments>
#
# <folder>/<terminal> has the command that starts the agent again. If it is there once the agent is
# gone, this waits for Enter and then runs it. With --asleep for the agent it waits right away.
dir=$1; shift
me=$dir/$HC_TERMINAL_ID
asleep=$(printf Asleep | base64)
clear=$(printf '\033[2J\033[3J\033[H')
rest() {
	mode=$(stty -g); stty -echo
	# It takes nothing (OSC 7501), so the core refuses what is sent here and says so.
	printf '\033[0m\033[?2004l%s\033]7501;state=blocked:app=karas:msg=%s\033\\' "$1" "$asleep"
	# Only an empty line wakes it. Anything else was forced on it, and nothing runs that.
	until IFS= read -r line && [ -z "$line" ] && [ -s "$me" ]; do :; done
	printf '\033]7501;state=clear\033\\'
	stty "$mode"
	again=$(cat "$me"); rm -f "$me"
}
# The agent gets a group of its own, so what is pressed for it doesn't reach this.
set -m
# Pressed for one that has just left. Not ignored, or the next agent would ignore it, too.
trap : INT QUIT TSTP
again=
if [ "$1" = --asleep ]; then
	rest "$clear"
else
	rm -f "$me"
fi
while :; do
	since=$(date +%s)
	if [ -n "$again" ]; then eval "$again"; else "$@"; fi
	code=$?
	if [ -s "$me" ]; then
		rest "$clear"
	elif [ -n "$again" ] && [ $code != 0 ] && [ $code != 130 ] && [ $(($(date +%s) - since)) -lt 30 ]; then
		# It didn't start. What it said stays on the screen, and the session stays, too.
		printf '%s\n' "$again" > "$me"
		rest ''
	else
		exit $code
	fi
done
