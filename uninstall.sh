#!/bin/sh
set -eu
portal_helper="$HOME/.local/bin/selio-file-portal.py"
portal_state="${XDG_CONFIG_HOME:-$HOME/.config}/selio/file-portal-state.json"
if [ -f "$portal_state" ]; then
    if ! "$HOME/.local/bin/selio" set global_file_chooser system; then
        printf '%s\n' 'Cannot safely restore the file chooser; installation retained.' >&2
        exit 1
    fi
fi
rm -f "$portal_helper" "${XDG_DATA_HOME:-$HOME/.local/share}/selio/selio.portal"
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
