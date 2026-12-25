#!/bin/bash
# Does this Mac's lock screen show music at all, and if so, whose? First Chrome's, then Nyckel's.
set -u; export NYCKEL_CONFIG_DIR=$PWD/conf NYCKEL_CACHE_DIR=$PWD/cache NYCKEL_UPDATE_FROM=http://127.0.0.1:1; sw_vers
python3 trial/server.py "$PWD/conf" > server.log 2>&1 & for i in $(seq 20); do grep -q ready server.log && break; sleep 1; done
look() { echo "$1: $(perl -e 'alarm 20; exec @ARGV' osascript -l JavaScript trial/now.js "${@:2}" 2>&1 | cut -c1-330)"; }
lock() { python3 -c "import ctypes; ctypes.CDLL('/System/Library/PrivateFrameworks/login.framework/Versions/Current/login').SACLockScreenImmediate()"; }
says() { sudo log show --last "$1" --info --debug --style compact --predicate '(process == "loginwindow" OR process CONTAINS "ScreenLock" OR process CONTAINS "SecurityAgent") AND (eventMessage CONTAINS[c] "playing" OR eventMessage CONTAINS[c] "media" OR subsystem CONTAINS[c] "media" OR category CONTAINS[c] "media")' 2>/dev/null | cut -c1-330 | head -40; }
clang -fobjc-arc -framework Foundation -o classes trial/classes.m && ./classes | cut -c1-900
echo '-- loginwindow'; strings -a /System/Library/CoreServices/loginwindow.app/Contents/MacOS/loginwindow | grep -i "nowplaying\|now playing\|mediaremote\|MRMedia\|MRNow\|mediacontrol" | sort -u | head -60; otool -L /System/Library/CoreServices/loginwindow.app/Contents/MacOS/loginwindow | grep -i "media\|login\|music"
defaults read com.apple.loginwindow 2>/dev/null | head -20; defaults read /Library/Preferences/com.apple.loginwindow 2>/dev/null | head -20; defaults read com.apple.controlcenter 2>/dev/null | grep -i play
if [ "$1" = other ]; then "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" --no-first-run --no-default-browser-check --autoplay-policy=no-user-gesture-required --user-data-dir=$PWD/chrome http://127.0.0.1:4555/page.html > /dev/null 2>&1 &
else curl -fsSL --retry 3 -o Nyckel.dmg https://github.com/luxenux/nyckel/releases/download/v0.6.5/Nyckel.dmg; hdiutil attach -quiet -mountpoint /tmp/disk Nyckel.dmg; cp -R /tmp/disk/Nyckel.app .; Nyckel.app/Contents/MacOS/nyckel > app.log 2>&1 & sleep 10; osascript -e 'tell application "System Events" to key code 49'; fi
sleep 14; look playing; screencapture -x shot-1-open.png; lock; sleep 8; sudo screencapture -x shot-2-locked.png; look locked
osascript -e 'tell application "System Events" to key code 53' >/dev/null 2>&1; sleep 4; sudo screencapture -x shot-3-later.png; echo '-- the lock screen says'; says 2m; echo '-- server'; cat server.log
