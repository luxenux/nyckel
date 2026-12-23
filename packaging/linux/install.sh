#!/bin/sh
# Installs Nyckel for you alone, no password needed, and adds it to your app launcher.
#   ./install.sh               install, or update an earlier install
#   ./install.sh --uninstall   take it away again. Your settings stay in ~/.config/nyckel
set -eu
here=$(cd "$(dirname "$0")" && pwd)
bin=$HOME/.local/bin
data=${XDG_DATA_HOME:-$HOME/.local/share}
icons=$data/icons/hicolor

refresh() {
    # Each desktop keeps its own index of apps. Most notice by themselves; this makes it immediate.
    if command -v update-desktop-database >/dev/null 2>&1; then update-desktop-database -q "$data/applications" || true; fi
    if [ -f "$icons/icon-theme.cache" ] && command -v gtk-update-icon-cache >/dev/null 2>&1; then gtk-update-icon-cache -qtf "$icons" || true; fi
    for k in kbuildsycoca6 kbuildsycoca5; do if command -v $k >/dev/null 2>&1; then $k >/dev/null 2>&1 || true; break; fi; done
}

if [ "${1:-}" = "--uninstall" ]; then
    rm -f "$bin/nyckel" "$data/applications/nyckel.desktop" "$icons/scalable/apps/nyckel.svg"
    for s in 16 24 32 48 64 128 256 512; do rm -f "$icons/${s}x${s}/apps/nyckel.png"; done
    refresh; echo "Nyckel is uninstalled."; exit 0
fi

[ -f "$here/nyckel" ] || { echo "The nyckel program should be next to this script. Unpack the whole download first." >&2; exit 1; }
mkdir -p "$bin" "$data/applications" "$icons/scalable/apps"
# Copied beside and then swapped in, so updating while Nyckel is open is safe.
cp "$here/nyckel" "$bin/.nyckel.new"; chmod 755 "$bin/.nyckel.new"; mv -f "$bin/.nyckel.new" "$bin/nyckel"
cp "$here/icons/nyckel.svg" "$icons/scalable/apps/nyckel.svg"
for s in 16 24 32 48 64 128 256 512; do mkdir -p "$icons/${s}x${s}/apps"; cp "$here/icons/$s.png" "$icons/${s}x${s}/apps/nyckel.png"; done
# The full path, because launchers don't always look in ~/.local/bin.
path=$(printf '%s' "$bin/nyckel" | sed 's/[\\&|]/\\&/g')
sed -e "s|^Exec=nyckel\$|Exec=\"$path\"|" -e "s|^TryExec=nyckel\$|TryExec=$path|" "$here/nyckel.desktop" > "$data/applications/nyckel.desktop"
refresh
echo "Nyckel is installed. Look for it in your app launcher."
