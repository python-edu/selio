#!/bin/sh
set -eu
case "${1-}" in
    '') set -- ;;
    --password-edit) set -- --features password-edit ;;
    *) echo 'Usage: sh install.sh [--password-edit]' >&2; exit 2 ;;
esac
cd "$(dirname "$0")"
cargo build --locked --release --no-default-features "$@"
bin="$HOME/.local/bin"
apps="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
mkdir -p "$bin" "$apps"
# Replace the directory entry, not its target (including old development symlinks).
tmp=$(mktemp "$bin/.selio.XXXXXX")
trap 'rm -f "$tmp"' EXIT
install -m 755 target/release/selio "$tmp"
mv -fT "$tmp" "$bin/selio"
cat > "$apps/selio.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=Selio
Exec=selio
Terminal=false
Categories=Utility;
DESKTOP
printf '%s\n' 'Selio installed in ~/.local/bin. Ensure it is on your desktop and shell PATH.'
