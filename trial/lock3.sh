#!/bin/bash
# Would Apple's own players show up on this Mac's lock screen?
set -u; sw_vers; clang -fobjc-arc -framework Foundation -o classes trial/classes.m && ./classes
look() { echo "$1: $(perl -e 'alarm 20; exec @ARGV' osascript -l JavaScript trial/now.js 2>&1 | cut -c1-300)"; }
python3 -c "
import wave,math,struct
w=wave.open('song.wav','wb'); w.setnchannels(1); w.setsampwidth(2); w.setframerate(22050); w.writeframes(b''.join(struct.pack('<h',int(5000*math.sin(i/16))) for i in range(22050*200)))"
afconvert -f m4af -d aac song.wav "A song for Apple.m4a"
if [ "$1" = music ]; then open -a Music; sleep 12; screencapture -x shot-0.png; for b in "Start Listening" "Not Now" "Continue" "OK"; do perl -e 'alarm 8; exec @ARGV' osascript -e "tell application \"System Events\" to tell process \"Music\" to click (first button of (entire contents of window 1) whose name is \"$b\")" >/dev/null 2>&1; done; open -a Music "A song for Apple.m4a"; sleep 10
else open -a "QuickTime Player" "A song for Apple.m4a"; sleep 8; osascript -e 'tell application "System Events" to key code 49'; sleep 4; fi
look playing; screencapture -x shot-1-open.png
python3 -c "import ctypes; ctypes.CDLL('/System/Library/PrivateFrameworks/login.framework/Versions/Current/login').SACLockScreenImmediate()"; sleep 8; sudo screencapture -x shot-2-locked.png; look locked
for i in 1 2 3; do osascript -e 'tell application "System Events" to key code 123' >/dev/null 2>&1; sleep 1; sudo screencapture -x shot-3-awake-$i.png; done
