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
# Exec uses the actual installed path; graphical sessions need not inherit
# the shell's PATH. Escape the two layers (Exec quoting and desktop strings).
exec_path=$(printf '%s' "$bin/selio" | sed 's/\\/\\\\/g; s/["$`]/\\&/g; s/%/%%/g; s/\\/\\\\/g')
cat > "$apps/selio.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Selio
Exec="$exec_path"
Terminal=false
Categories=Utility;
DESKTOP
printf '%s\n' 'Selio installed in ~/.local/bin and registered in the desktop application menu.'

# Only configure a running i3 session. Never change other desktops.
if [ -f ./i3-hotkeys.py ]; then
    install -m 644 ./i3-hotkeys.py "$bin/selio-i3-hotkeys.py"
    if command -v i3-msg >/dev/null 2>&1; then
        if command -v python3 >/dev/null 2>&1; then
            python3 "$bin/selio-i3-hotkeys.py" install || printf '%s\n' 'Selio installed; i3 shortcut setup was skipped or rolled back.'
        else
            printf '%s\n' 'Python 3 unavailable; i3 shortcut setup was skipped.'
        fi
    fi
fi

# Install dormant portal assets; never change the user's chooser here.
if [ -f ./file-portal.py ] && [ -f ./selio.portal ]; then
    install -m 644 ./file-portal.py "$bin/selio-file-portal.py"
    portal_assets="${XDG_DATA_HOME:-$HOME/.local/share}/selio"
    mkdir -p "$portal_assets"
    install -m 644 ./selio.portal "$portal_assets/selio.portal"
fi
