#!/bin/sh
# An isolated server fixture. Does not connect to mygit or build Selio.
set -eu
script=$(cd "$(dirname "$0")/.." && pwd)/release/publish.sh
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export HOME="$tmp/home"
mkdir -p "$HOME/selio/releases" "$HOME/.bin" "$tmp/work"
git init -q --bare --initial-branch=main "$HOME/selio/selio.git"
git -C "$tmp/work" init -q --initial-branch=main
printf '[package]\nname = "selio"\nversion = "0.3.0"\n' > "$tmp/work/Cargo.toml"
git -C "$tmp/work" add Cargo.toml
git -C "$tmp/work" -c user.name=Tester -c user.email=test@example.invalid commit -qm fixture
git -C "$tmp/work" push -q "$HOME/selio/selio.git" main
git --git-dir="$HOME/selio/selio.git" config user.name Tester
git --git-dir="$HOME/selio/selio.git" config user.email test@example.invalid
commit=$(git -C "$tmp/work" rev-parse HEAD)
base="$HOME/selio/releases/.build-v0.3.0-$commit"
mkdir -p "$base/linux" "$tmp/package"
cat > "$HOME/.bin/publish-release" <<'MOCK'
#!/bin/sh
set -eu
test "$1" = selio
test -f "$HOME/selio/releases/v0.3.0/latest.toml"
printf '%s\n' "$1" >> "$HOME/published"
MOCK
chmod +x "$HOME/.bin/publish-release"
for variant in readonly password-edit; do
    printf 'version=0.3.0\ncommit=%s\nplatform=linux-x86_64\nvariant=%s\n' "$commit" "$variant" > "$tmp/package/RELEASE.txt"
    tar -czf "$base/linux/selio-linux-x86_64-$variant.tar.gz" -C "$tmp/package" RELEASE.txt
done
# Incomplete release is not published.
if sh "$script"; then exit 1; fi
test ! -e "$HOME/published"
test ! -e "$HOME/selio/releases/v0.3.0"
mkdir -p "$base/windows"
python3 - "$base/windows" "$commit" <<'PY'
import sys, zipfile
from pathlib import Path
root, commit = Path(sys.argv[1]), sys.argv[2]
for variant in ("readonly", "password-edit"):
    with zipfile.ZipFile(root / f"selio-windows-x86_64-{variant}.zip", "w") as z:
        z.writestr("RELEASE.txt", f"version=0.3.0\ncommit={commit}\nplatform=windows-x86_64\nvariant={variant}\n")
PY
sh "$script"
test -f "$HOME/published"
test ! -e "$base"
test "$(git --git-dir="$HOME/selio/selio.git" rev-parse 'v0.3.0^{commit}')" = "$commit"
(cd "$HOME/selio/releases/v0.3.0" && sha256sum -c SHA256SUMS)
sh "$script"
# An existing corrupted release cannot be republished.
printf '\ncorrupted\n' >> "$HOME/selio/releases/v0.3.0/selio-windows-x86_64-readonly.zip"
if sh "$script"; then exit 1; fi
test "$(wc -l < "$HOME/published")" -eq 2
