#!/bin/bash
# Nyckel's own player on the lock screen, in the real Nyckel. Runs after menu.sh or by itself.
set -u; export NYCKEL_CONFIG_DIR=$PWD/conf2 NYCKEL_CACHE_DIR=$PWD/cache2 NYCKEL_UPDATE_FROM=http://127.0.0.1:1; unset NYCKEL_SILENT; sw_vers -productVersion; osascript -e 'tell application "System Events" to tell appearance preferences to set dark mode to false'
pkill -f trial/server.py; sleep 1; clang -framework ApplicationServices -o click trial/click.c 2>/dev/null; python3 trial/server.py "$PWD/conf2" > server2.log 2>&1 & for i in $(seq 20); do grep -q ready server2.log && break; sleep 1; done
[ -d Nyckel.app ] || { curl -fsSL --retry 3 -o Nyckel.dmg https://github.com/luxenux/nyckel/releases/download/v0.6.5/Nyckel.dmg; hdiutil attach -quiet -mountpoint /tmp/disk Nyckel.dmg; cp -R /tmp/disk/Nyckel.app .; cp target/debug/nyckel Nyckel.app/Contents/MacOS/nyckel; codesign --force --deep -s - Nyckel.app; }
Nyckel.app/Contents/MacOS/nyckel > app2.log 2>&1 & A=$!; sleep 8
look() { echo "$1: $(perl -e 'alarm 20; exec @ARGV' osascript -l JavaScript trial/now.js 2>&1 | grep -o '"playing":[a-z0-9]*\|"Title":"[^"]*"\|"ElapsedTime":"[0-9]*' | tr '\n' ' ')"; }
says() { python3 - "$1" <<'P'
import ctypes, sys
f = ctypes.CDLL('/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation'); f.CFStringCreateWithCString.restype = ctypes.c_void_p; f.CFStringCreateWithCString.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_uint32]; f.CFNotificationCenterGetDistributedCenter.restype = ctypes.c_void_p; f.CFNotificationCenterPostNotification.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_bool]
f.CFNotificationCenterPostNotification(f.CFNotificationCenterGetDistributedCenter(), f.CFStringCreateWithCString(None, sys.argv[1].encode(), 0x08000100), None, None, True)
P
}
B=$(osascript -e 'tell application "Finder" to get bounds of window of desktop'); W=$(echo "$B" | cut -d, -f3 | tr -d ' '); H=$(echo "$B" | cut -d, -f4 | tr -d ' '); L=$(((W - 336) / 2)); T=$(((H - 252) / 2)); at() { echo "$((L + $1)) $((T + $2))"; }
osascript -e 'tell application "System Events" to key code 49'; sleep 3; look playing
python3 -c "import ctypes; ctypes.CDLL('/System/Library/PrivateFrameworks/login.framework/Versions/Current/login').SACLockScreenImmediate()"; sleep 6; sudo screencapture -x shot-lock-1.png; look locked
./click click $(at 168 208); sleep 2; look 'Pause clicked'; sudo screencapture -x shot-lock-2-paused.png; ./click click $(at 168 208); sleep 2; look 'Play clicked'; ./click click $(at 230 208); sleep 2.5; look 'Next clicked'; ./click click $(at 200 138); sleep 2; look 'song clicked at about 0:56'
osascript -e 'tell application "System Events" to keystroke "abc"'; sleep 1; sudo screencapture -x shot-lock-3-typed.png
echo "processor time, locked and playing, 15 s: $(ps -o time= -p $A) -> $(sleep 15; ps -o time= -p $A)"
look 'a moment later'; says com.apple.screenIsUnlocked; sleep 1.5; sudo screencapture -x shot-lock-4-told-unlocked.png; echo "the same without the player: $(ps -o time= -p $A) -> $(sleep 15; ps -o time= -p $A)"; says com.apple.screenIsLocked; sleep 2; sudo screencapture -x shot-lock-5-again.png; ./click click $(at 230 208); sleep 2.5; look 'Next clicked, second time'; sleep 2; sudo screencapture -x shot-lock-6-next-cover.png; kill -0 $A && echo 'still running'; echo '-- app'; cat app2.log
