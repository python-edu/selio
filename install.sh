#!/bin/sh
set -eu
[ "$#" -le 1 ] || { echo 'Choose one installation mode.' >&2; exit 2; }
cd "$(dirname "$0")"
case "${1-}" in
    --binary)
        [ "$#" -eq 1 ] || exit 2
        source=./selio
        ;;
    ''|--password-edit)
        [ ! -f .git ] || { echo 'Install from the primary checkout, not a linked worktree.' >&2; exit 1; }
        case "${1-}" in
            '') set -- ;;
            --password-edit) set -- --features password-edit ;;
        esac
        cargo build --locked --release --target-dir target --no-default-features "$@"
        source=target/release/selio
        ;;
    *) echo 'Usage: sh install.sh [--password-edit | --binary]' >&2; exit 2 ;;
esac
[ -f "$source" ] || { echo 'Missing Selio executable.' >&2; exit 1; }
bin="$HOME/.local/bin"
apps="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
mkdir -p "$bin" "$apps"
# Replace the directory entry, not its target (including old development symlinks).
tmp=$(mktemp "$bin/.selio.XXXXXX")
trap 'rm -f "$tmp"' EXIT
install -m 755 "$source" "$tmp"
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
