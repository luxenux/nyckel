#!/usr/bin/env bash
# Runs a private Navidrome on 127.0.0.1 over a generated library, with its Jellyfin-compatible API
# switched on at /jellyfin.  usage: serve.sh DIR [PORT]   (DIR contains music/ and data/)
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"; dir="$1"; . "$here/demo.env"
export ND_ADDRESS=127.0.0.1 ND_PORT="${2:-4633}" ND_MUSICFOLDER="$dir/music" ND_DATAFOLDER="$dir/data" ND_CACHEFOLDER="$dir/cache"
export ND_DEVAUTOCREATEADMINPASSWORD="$NYCKEL_DEMO_PASS" ND_ENABLEINSIGHTSCOLLECTOR=false ND_ENABLEEXTERNALSERVICES=false ND_LOGLEVEL=warn ND_AUTOIMPORTPLAYLISTS=true ND_JELLYFIN_ENABLED=true ND_LYRICSPRIORITY=".ttml,.lrc,.txt,embedded"
exec navidrome --nobanner --configfile "$here/navidrome.toml"
