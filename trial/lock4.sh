#!/bin/bash
set -u; sw_vers -productVersion; clang -fobjc-arc -framework Cocoa -o lockwin trial/lockwin.m && clang -framework ApplicationServices -o click trial/click.c 2>/dev/null
B=$(osascript -e 'tell application "Finder" to get bounds of window of desktop'); W=$(echo "$B" | cut -d, -f3); H=$(echo "$B" | cut -d, -f4); X=$((W / 2)); Y=$((H / 2 + 20)); echo "screen $W x $H, button at $X $Y"
./lockwin "$1" > win.log 2>&1 & sleep 3; screencapture -x shot-1-open.png; ./click click $X $Y; sleep 1; echo '-- before locking'; cat win.log
python3 -c "import ctypes; ctypes.CDLL('/System/Library/PrivateFrameworks/login.framework/Versions/Current/login').SACLockScreenImmediate()"; sleep 7; sudo screencapture -x shot-2-locked.png; ./click click $X $Y; sleep 1.5; sudo screencapture -x shot-3-clicked.png; sudo ./click click $X $Y; sleep 1.5; sudo screencapture -x shot-4-clicked-again.png; echo '-- after locking'; cat win.log
