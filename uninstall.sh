#!/bin/sh
set -eu
rm -f "$HOME/.local/bin/selio" "${XDG_DATA_HOME:-$HOME/.local/share}/applications/selio.desktop"
printf '%s\n' 'Selio removed. Configuration and password store preserved.'
