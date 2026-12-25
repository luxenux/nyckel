#!/bin/bash
# The panel under the icon in the menu bar, in the real Nyckel, with a real pointer.
set -u; export NYCKEL_CONFIG_DIR=$PWD/conf NYCKEL_CACHE_DIR=$PWD/cache NYCKEL_UPDATE_FROM=http://127.0.0.1:1 NYCKEL_SILENT=1; sw_vers -productVersion
clang -framework ApplicationServices -o click trial/click.c 2>/dev/null; python3 trial/server.py "$PWD/conf" > server.log 2>&1 & for i in $(seq 20); do grep -q ready server.log && break; sleep 1; done
curl -fsSL --retry 3 -o Nyckel.dmg https://github.com/luxenux/nyckel/releases/download/v0.6.5/Nyckel.dmg; hdiutil attach -quiet -mountpoint /tmp/disk Nyckel.dmg; cp -R /tmp/disk/Nyckel.app .; cp target/debug/nyckel Nyckel.app/Contents/MacOS/nyckel; codesign --force --deep -s - Nyckel.app
Nyckel.app/Contents/MacOS/nyckel > app.log 2>&1 & A=$!; sleep 9
ax() { perl -e 'alarm 15; exec @ARGV' osascript -e "tell application \"System Events\" to tell (first process whose unix id is $A) to $1" 2>&1; }
look() { echo "$1: $(perl -e 'alarm 20; exec @ARGV' osascript -l JavaScript trial/now.js 2>&1 | grep -o '"playing":[a-z0-9]*\|"Title":"[^"]*"\|"ElapsedTime":"[0-9]*' | tr '\n' ' ') | open: $(ax 'get exists window "Nyckel"')$(ax 'get subrole of windows') shown: $(ax 'get visible') front: $(ax 'get frontmost')"; }
osascript -e 'tell application "System Events" to key code 49'; sleep 3
P=$(ax 'get position of menu bar item 1 of menu bar 2'); Z=$(ax 'get size of menu bar item 1 of menu bar 2'); echo "icon at $P, $Z"; X=$(( ${P%%,*} + ${Z%%,*} / 2 )); Y=12
look start; ./click click $X $Y; sleep 1.5; screencapture -x shot-1-open.png; look 'panel open'
W=$(ax 'get position of (first window whose size is {336, 322})'); echo "panel at $W"; L=${W%%,*}; T=${W##*, }; at() { echo "$((L + $1)) $((T + $2))"; }
(sleep 4; sample $A 1 -mayDie 2>/dev/null | sed -n '/com.apple.main-thread/,/^    [0-9]* Thread/p' | cut -c1-170 | awk 'NR<=12 || /nyckel|NSAcc|AX/' | head -60 > sample.txt) & echo "what a screen reader finds:"; N='(first window whose size is {336, 322})'; for q in "role of UI elements of $N" "description of buttons of $N" "enabled of buttons of $N" "value of static texts of $N" "{description, value} of slider 1 of $N"; do echo "  $q: $(ax "get $q" | cut -c1-400)"; done
echo '-- what the app was doing then'; cat sample.txt; ./click move $(at 230 208); sleep .6; screencapture -x shot-2-pointing.png; ./click click $(at 230 208); sleep 2.5; look 'after Next'; screencapture -x shot-3-next.png
./click click $(at 168 208); sleep 1.5; look 'after Pause'; ./click click $(at 168 208); sleep 1; ./click drag $(at 60 138) $(at 200 138); sleep 2; look 'after dragging to about 0:56'; screencapture -x shot-4-dragged.png
./click click 500 700; sleep 1; look 'clicked beside it'; ./click click $X $Y; sleep 1; look 'opened again'; ./click click $X $Y; sleep 1; look 'icon clicked again'; ./click click $X $Y; sleep 1; osascript -e 'tell application "System Events" to key code 53'; sleep 1; look 'escape'
echo "-- hidden window"; ax 'set visible to false'; sleep 2; look hidden; ./click click $X $Y; sleep 1.5; screencapture -x shot-5-hidden.png; look 'panel over a hidden Nyckel'; ./click click $(at 230 208); sleep 2.5; look 'Next while hidden'; screencapture -x shot-6-hidden-next.png
osascript -e 'tell application "System Events" to tell appearance preferences to set dark mode to true'; sleep 2.5; screencapture -x shot-7-dark.png; ./click click $(at 80 282); sleep 2.5; look 'Open Nyckel'; screencapture -x shot-8-back.png
./click click $X $Y; sleep 1; echo "processor time, open 10 s: $(ps -o time= -p $A) -> $(sleep 10; ps -o time= -p $A)"; ./click click $X $Y; sleep 1; echo "closed 10 s: $(ps -o time= -p $A) -> $(sleep 10; ps -o time= -p $A)"
./click click $X $Y; sleep 1; ./click click $(at 270 282); sleep 3; kill -0 $A 2>/dev/null && echo 'STILL RUNNING' || echo 'Quit works'; echo '-- app'; cat app.log
