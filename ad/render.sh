#!/bin/sh
# Linux and Mac. Needs Node.js, FFmpeg and Chrome or Chromium.
cd "$(dirname "$0")" || exit 1
for p in node ffmpeg; do command -v $p >/dev/null || { echo "$p is missing. Arch: sudo pacman -S nodejs ffmpeg chromium. Ubuntu: sudo apt install nodejs ffmpeg. Mac: brew install node ffmpeg"; exit 1; }; done
exec node start.mjs
