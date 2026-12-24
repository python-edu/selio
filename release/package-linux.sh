#!/bin/sh
# Build both x86-64 Linux packages from a clean commit.
set -eu
cd "$(dirname "$0")/.."
[ "$(uname -s)" = Linux ] && [ "$(uname -m)" = x86_64 ] || {
    echo 'Build on x86-64 Linux.' >&2; exit 1;
}
[ -z "$(git status --porcelain)" ] || { echo 'Commit changes before packaging.' >&2; exit 1; }
version=$(sed -n 's/^version = "\([0-9][0-9.]*\)"$/\1/p' Cargo.toml)
case "$version" in ''|*[!0-9.]*) exit 1 ;; esac
commit=$(git rev-parse HEAD)
out="$PWD/dist/v$version"
mkdir -p "$out"
stage=$(mktemp -d "$out/.package.XXXXXX")
trap 'rm -rf "$stage"' EXIT
for variant in readonly password-edit; do
    set --
    [ "$variant" = readonly ] || set -- --features password-edit
    cargo build --locked --release --no-default-features --target-dir target/package --target x86_64-unknown-linux-gnu "$@"
    install -m 755 target/package/x86_64-unknown-linux-gnu/release/selio "$stage/selio"
    cp install.sh uninstall.sh "$stage/"
    printf 'version=%s\ncommit=%s\nplatform=linux-x86_64\nvariant=%s\n' "$version" "$commit" "$variant" > "$stage/RELEASE.txt"
    name="selio-linux-x86_64-$variant.tar.gz"
    tar -czf "$stage/$name" -C "$stage" selio install.sh uninstall.sh RELEASE.txt
    mv -f "$stage/$name" "$out/$name"
    printf '%s\n' "$out/$name"
done
