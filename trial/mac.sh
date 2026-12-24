#!/bin/bash
set -u; export NYCKEL_CONFIG_DIR=$PWD/conf NYCKEL_CACHE_DIR=$PWD/cache NYCKEL_SILENT=1
python3 trial/server.py "$PWD/conf" > server.log 2>&1 & S=$!; for i in $(seq 30); do grep -q ready server.log && break; sleep 1; done
A=Nyckel.app/Contents; mkdir -p $A/MacOS $A/Resources; cp packaging/macos/Info.plist $A/; cp packaging/macos/nyckel.icns $A/Resources/; cp target/release/nyckel "$A/MacOS/$(/usr/libexec/PlistBuddy -c 'Print CFBundleExecutable' $A/Info.plist)"; codesign -s - --force Nyckel.app
# A person starts the first song in the window: a Mac only lists what has played.
printf 'wait 0.5\nkey Space\nwait 600\n' > script; export NYCKEL_SCRIPT=$PWD/script NYCKEL_OUT=$PWD
sw_vers; "$A/MacOS/$(/usr/libexec/PlistBuddy -c 'Print CFBundleExecutable' $A/Info.plist)" > app.log 2>&1 & N=$!; sleep 10
bad=(); check() { if grep -Eq -- "$2" <<< "$3"; then echo "  ok   $1"; else echo "  BAD  $1"; bad+=("$1"); fi; }
why() { sudo log show --last 3m --info --debug --style compact --predicate 'process == "mediaremoted" OR (process == "nyckel" AND subsystem CONTAINS "edia")' 2>/dev/null | grep -i "nyckel\|nowplaying app\|playbackstate" | cut -c1-420 | "$@"; }
look() { O=$(perl -e 'alarm 20; exec @ARGV' osascript -l JavaScript trial/now.js "${@:2}" 2>&1); echo "$1: $O"; }
look 'before it played'; for i in $(seq 14); do look playing; grep -q Title <<< "$O" && break; sleep 4; done; grep -q Title <<< "$O" || { echo '-- why'; why head -60; }; check 'the song' 'Title":"Första låten' "$O"; check 'its album' 'With a cover' "$O"; check 'plays' 'PlaybackRate":"1' "$O"; check 'its length' 'Duration":"90' "$O"; check 'its cover' 'Artwork' "$O"; screencapture -x shot-playing.png
perl -e 'alarm 20; exec @ARGV' osascript -e 'tell application "System Events" to tell process "ControlCenter" to click (first menu bar item of menu bar 1 whose description contains "Control Cent")' 2>&1; sleep 3; screencapture -x shot-control-centre.png; perl -e 'alarm 10; exec @ARGV' osascript -e 'tell application "System Events" to key code 53' 2>&1
look 'to 60 s' to 60; check 'the seek bar seeks' 'ElapsedTime":"6[0-9]' "$O"
look pause 1; check 'pause pauses' 'PlaybackRate":"0' "$O"; look toggle 2; check 'the play key plays again' 'PlaybackRate":"1' "$O"
look next 4; check 'next is the next song' 'Title":"Second song' "$O"; look next 4; sleep 2; look 'a bit later'; check 'and the next' 'Title":"Third song' "$O"; check 'its cover' 'Artwork' "$O"; look previous 5; look 'previous again' 5; check 'and back' 'Title":"(Second|F)' "$O"
echo "footprint: $(footprint -p $N 2>/dev/null | grep -m1 -i footprint)"; echo '-- the Mac says'; why tail -25; echo '-- server'; cat server.log; echo '-- app'; cat app.log; kill $N $S; [ ${#bad[@]} = 0 ] && echo 'all good' || { printf 'not right: %s\n' "${bad[@]}"; exit 1; }
