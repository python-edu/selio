#!/bin/sh
set -eu
helper="$HOME/.local/bin/selio-i3-hotkeys.py"
if [ -f "$helper" ]; then
    if command -v python3 >/dev/null 2>&1 && python3 "$helper" uninstall; then
        rm -f "$helper"
    else
        printf '%s\n' 'Could not restore managed i3 shortcuts; helper and state retained.'
    fi
fi
rm -f "$HOME/.local/bin/selio" "${XDG_DATA_HOME:-$HOME/.local/share}/applications/selio.desktop"
printf '%s\n' 'Selio removed. Configuration and password store preserved.'
