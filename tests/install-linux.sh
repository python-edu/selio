#!/bin/sh
# Exercise binary install, upgrade and removal in an isolated fake home.
set -eu
cd "$(dirname "$0")/.."
root=$PWD
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export HOME="$tmp/home with spaces"
export XDG_DATA_HOME="$HOME/data"
mkdir -p "$HOME/.local/bin" "$HOME/.config/selio" "$HOME/.password-store" "$tmp/package"
printf 'settings\n' > "$HOME/.config/selio/config.toml"
printf 'encrypted fixture\n' > "$HOME/.password-store/test.gpg"
printf 'development binary\n' > "$tmp/development"
ln -s "$tmp/development" "$HOME/.local/bin/selio"
cp "$root/install.sh" "$root/uninstall.sh" "$tmp/package/"
cd "$tmp/package"
# No binary: fail before modifying the old installation.
if sh install.sh --binary; then exit 1; fi
test -L "$HOME/.local/bin/selio"
# Source install in a linked checkout must stop before invoking Cargo.
printf 'gitdir: fake-worktree\n' > .git
if sh install.sh --password-edit; then exit 1; fi
rm .git
test -L "$HOME/.local/bin/selio"
printf 'binary fixture\n' > selio
sh install.sh --binary
test ! -L "$HOME/.local/bin/selio"
test -x "$HOME/.local/bin/selio"
cmp selio "$HOME/.local/bin/selio"
test "$(cat "$tmp/development")" = 'development binary'
test -f "$XDG_DATA_HOME/applications/selio.desktop"
# A desktop application launcher must not depend on ~/.local/bin in PATH.
grep -Fx "Exec=\"$HOME/.local/bin/selio\"" "$XDG_DATA_HOME/applications/selio.desktop" >/dev/null
if command -v desktop-file-validate >/dev/null 2>&1; then
    desktop-file-validate "$XDG_DATA_HOME/applications/selio.desktop"
fi
printf 'updated binary fixture\n' > selio
sh install.sh --binary
cmp selio "$HOME/.local/bin/selio"
grep -Fx "Exec=\"$HOME/.local/bin/selio\"" "$XDG_DATA_HOME/applications/selio.desktop" >/dev/null
sh uninstall.sh
test ! -e "$HOME/.local/bin/selio"
test ! -e "$XDG_DATA_HOME/applications/selio.desktop"
test "$(cat "$HOME/.config/selio/config.toml")" = settings
test "$(cat "$HOME/.password-store/test.gpg")" = 'encrypted fixture'
echo 'Linux binary installation smoke test passed.'
