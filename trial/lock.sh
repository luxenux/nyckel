#!/bin/bash
# The released Nyckel on a Mac that gets locked: what does the Mac show, and does it still listen?
set -u; export NYCKEL_CONFIG_DIR=$PWD/conf NYCKEL_CACHE_DIR=$PWD/cache NYCKEL_UPDATE_FROM=http://127.0.0.1:1
sw_vers; system_profiler SPAudioDataType | grep -A6 -i "output\|default" | head -20
curl -fsSL --retry 3 -o Nyckel.dmg https://github.com/luxenux/nyckel/releases/download/v0.6.5/Nyckel.dmg; hdiutil attach -quiet -mountpoint /tmp/disk Nyckel.dmg; cp -R /tmp/disk/Nyckel.app .
python3 trial/server.py "$PWD/conf" > server.log 2>&1 & for i in $(seq 20); do grep -q ready server.log && break; sleep 1; done
look() { echo "$1: $(perl -e 'alarm 20; exec @ARGV' osascript -l JavaScript trial/now.js "${@:2}" 2>&1 | cut -c1-420)"; }
locked() { ioreg -n Root -d1 -a | plutil -extract IOConsoleUsers json -o - - 2>/dev/null | grep -o 'CGSSessionScreenIsLocked[^,}]*' || echo 'not locked'; }
[ "${1:-}" = silent ] && export NYCKEL_SILENT=1
Nyckel.app/Contents/MacOS/nyckel > app.log 2>&1 & N=$!; sleep 12
osascript -e 'tell application "System Events" to key code 49'; sleep 6; look 'playing'; screencapture -x shot-1-open.png
echo "== locking"; python3 -c "import ctypes; print(ctypes.CDLL('/System/Library/PrivateFrameworks/login.framework/Versions/Current/login').SACLockScreenImmediate())"; sleep 6; locked
sudo screencapture -x shot-2-locked.png || screencapture -x shot-2-locked.png; look 'locked'; T=$(ps -o time= -p $N); sleep 5; echo "cpu $T -> $(ps -o time= -p $N)"; look 'locked, 5 s later'
wc -l < server.log; look 'pause while locked' 1; look 'play while locked' 0; look 'next while locked' 4; sleep 3; look 'and then'; look 'next again' 4; sleep 3; look 'and then'; echo '-- server'; cat server.log
sample $N 2 -file sample.txt >/dev/null 2>&1; grep -m1 -A28 "main-thread\|Main Thread\|Thread_.*com.apple.main" sample.txt | cut -c1-190
sudo screencapture -x shot-3-locked.png; echo '-- app'; cat app.log; kill $N
