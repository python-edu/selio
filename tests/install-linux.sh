#!/bin/sh
# Exercise binary install, upgrade and removal in an isolated fake home.
set -eu
cd "$(dirname "$0")/.."
root=$PWD
if command -v python3 >/dev/null 2>&1; then python3 -B tests/file-portal.py; fi
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export HOME="$tmp/home with spaces"
export XDG_DATA_HOME="$HOME/data"
export XDG_CONFIG_HOME="$HOME/.config"
export SELIO_TEST_I3_CONFIG="$HOME/.config/i3/config"
export SELIO_TEST_I3_INCLUDE="$HOME/.config/i3/conf.d/rofi.conf"
mkdir -p "$(dirname "$SELIO_TEST_I3_INCLUDE")" "$tmp/fake-bin"
export PATH="$tmp/fake-bin:$PATH"
cat > "$tmp/fake-bin/i3-msg" <<'STUB'
#!/bin/sh
case "$*" in
    *get_version*)
        [ "${SELIO_TEST_I3_OFFLINE:-no}" != yes ] || exit 1
        printf '{"loaded_config_file_name":"%s","included_config_file_names":["%s"]}\n' "$SELIO_TEST_I3_CONFIG" "$SELIO_TEST_I3_INCLUDE"
        ;;
    *reload*) printf '[{"success":true}]\n' ;;
    *) exit 1 ;;
esac
STUB
cat > "$tmp/fake-bin/i3" <<'STUB'
#!/bin/sh
[ "$1" = -C ] && [ "$2" = -c ] && [ -f "$3" ] || exit 1
if [ "${SELIO_TEST_I3_INVALID:-no}" = yes ] && grep -q 'selio apps' "$SELIO_TEST_I3_INCLUDE"; then exit 1; fi
STUB
export SELIO_TEST_PORTAL_RESTART="$tmp/portal-restarts"
cat > "$tmp/fake-bin/systemctl" <<'STUB'
#!/bin/sh
[ "$*" = "--user restart xdg-desktop-portal.service" ] || exit 1
printf 'restart\n' >> "$SELIO_TEST_PORTAL_RESTART"
STUB
chmod +x "$tmp/fake-bin/systemctl"
chmod +x "$tmp/fake-bin/i3-msg" "$tmp/fake-bin/i3"
printf 'set $mod Mod4\ninclude ~/.config/i3/conf.d/*.conf\n' > "$SELIO_TEST_I3_CONFIG"
cat > "$SELIO_TEST_I3_INCLUDE" <<'I3'
bindsym $mod+d exec rofi -show drun
bindsym $mod+a exec rofi -show window
bindsym $mod+p exec --no-startup-id ~/.local/bin/passrofi
bindsym $mod+v exec ~/.local/bin/rofi-virsh
I3
cp "$SELIO_TEST_I3_INCLUDE" "$tmp/original-i3"
cp "$SELIO_TEST_I3_CONFIG" "$tmp/original-main"

mkdir -p "$HOME/.local/bin" "$HOME/.config/selio" "$HOME/.password-store" "$tmp/package"
printf 'settings\n' > "$HOME/.config/selio/config.toml"
printf 'encrypted fixture\n' > "$HOME/.password-store/test.gpg"
printf 'development binary\n' > "$tmp/development"
ln -s "$tmp/development" "$HOME/.local/bin/selio"
cp "$root/install.sh" "$root/uninstall.sh" "$root/i3-hotkeys.py" "$root/file-portal.py" "$root/selio.portal" "$tmp/package/"
cd "$tmp/package"
# No binary: fail before modifying the old installation.
if sh install.sh --binary; then exit 1; fi
test -L "$HOME/.local/bin/selio"
# Source install in a linked checkout must stop before invoking Cargo.
printf 'gitdir: fake-worktree\n' > .git
if sh install.sh --password-edit; then exit 1; fi
rm .git
test -L "$HOME/.local/bin/selio"
printf '#!/bin/sh\n[ "$1" = --initialize-password-defaults ]\n# binary fixture\n' > selio
sh install.sh --binary
test ! -L "$HOME/.local/bin/selio"
test -x "$HOME/.local/bin/selio"
cmp selio "$HOME/.local/bin/selio"
test "$(cat "$tmp/development")" = 'development binary'
test -f "$XDG_DATA_HOME/applications/selio.desktop"
test -f "$HOME/.local/bin/selio-file-portal.py"
test -f "$XDG_DATA_HOME/selio/selio.portal"
test ! -e "$XDG_CONFIG_HOME/xdg-desktop-portal"
test ! -e "$XDG_DATA_HOME/dbus-1/services"
test ! -e "$SELIO_TEST_PORTAL_RESTART"
if command -v python3 >/dev/null 2>&1; then
    grep -Fx 'bindsym $mod+a exec --no-startup-id ~/.local/bin/selio apps' "$SELIO_TEST_I3_INCLUDE"
    grep -Fx 'bindsym $mod+d exec --no-startup-id ~/.local/bin/selio windows' "$SELIO_TEST_I3_INCLUDE"
    grep -Fx 'bindsym $mod+p exec --no-startup-id ~/.local/bin/passrofi' "$SELIO_TEST_I3_INCLUDE"
    grep -Fx 'bindsym $mod+v exec ~/.local/bin/rofi-virsh' "$SELIO_TEST_I3_INCLUDE"
    cp "$SELIO_TEST_I3_INCLUDE" "$tmp/managed-i3"
fi
cmp "$SELIO_TEST_I3_CONFIG" "$tmp/original-main"
# A desktop application launcher must not depend on ~/.local/bin in PATH.
grep -Fx "Exec=\"$HOME/.local/bin/selio\"" "$XDG_DATA_HOME/applications/selio.desktop" >/dev/null
if command -v desktop-file-validate >/dev/null 2>&1; then
    desktop-file-validate "$XDG_DATA_HOME/applications/selio.desktop"
fi
printf '#!/bin/sh\n[ "$1" = --initialize-password-defaults ]\n# updated binary fixture\n' > selio
# Simulate an existing opt-in portal. Restart only on this upgrade.
touch "$XDG_CONFIG_HOME/selio/file-portal-state.json"
sh install.sh --binary
test "$(cat "$SELIO_TEST_PORTAL_RESTART")" = restart
rm "$XDG_CONFIG_HOME/selio/file-portal-state.json"
cmp selio "$HOME/.local/bin/selio"
grep -Fx "Exec=\"$HOME/.local/bin/selio\"" "$XDG_DATA_HOME/applications/selio.desktop" >/dev/null
if command -v python3 >/dev/null 2>&1; then
    cmp "$SELIO_TEST_I3_INCLUDE" "$tmp/managed-i3"
fi
SELIO_TEST_I3_OFFLINE=yes sh uninstall.sh
cmp "$SELIO_TEST_I3_INCLUDE" "$tmp/original-i3"
if command -v python3 >/dev/null 2>&1; then
    if SELIO_TEST_I3_INVALID=yes python3 ./i3-hotkeys.py install; then exit 1; fi
    cmp "$SELIO_TEST_I3_INCLUDE" "$tmp/original-i3"
    sed 's/rofi -show window/other-command/' "$tmp/original-i3" > "$SELIO_TEST_I3_INCLUDE"
    cp "$SELIO_TEST_I3_INCLUDE" "$tmp/unrelated"
    if python3 ./i3-hotkeys.py install; then exit 1; fi
    cmp "$SELIO_TEST_I3_INCLUDE" "$tmp/unrelated"
fi
test ! -e "$HOME/.local/bin/selio"
test ! -e "$XDG_DATA_HOME/applications/selio.desktop"
test "$(cat "$HOME/.config/selio/config.toml")" = settings
test "$(cat "$HOME/.password-store/test.gpg")" = 'encrypted fixture'
echo 'Linux binary installation smoke test passed.'
