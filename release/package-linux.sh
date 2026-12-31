#!/bin/sh
# Build both x86-64 Linux packages from a clean commit.
set -eu
[ "$#" -le 1 ] || { echo 'Usage: package-linux.sh [--upload]' >&2; exit 2; }
case "${1-}" in
    '') upload=no ;;
    --upload) upload=yes ;;
    *) echo 'Usage: package-linux.sh [--upload]' >&2; exit 2 ;;
esac
cd "$(dirname "$0")/.."
[ "$(uname -s)" = Linux ] && [ "$(uname -m)" = x86_64 ] || {
    echo 'Build on x86-64 Linux.' >&2; exit 1;
}
[ -z "$(git status --porcelain)" ] || { echo 'Commit changes before packaging.' >&2; exit 1; }
version=$(sed -n 's/^version = "\([0-9][0-9.]*\)"$/\1/p' Cargo.toml)
printf '%s\n' "$version" | grep -Eq '^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$' || exit 1
commit=$(git rev-parse HEAD)
if [ "$upload" = yes ]; then
    # Compare against the actual remote main before building.
    [ "$(git ls-remote --exit-code origin refs/heads/main | cut -f1)" = "$commit" ] || {
        echo 'HEAD must match origin main before uploading.' >&2; exit 1;
    }
    cargo test --locked
    cargo test --locked --features password-edit
fi
out="$PWD/dist/v$version"
mkdir -p "$out"
stage=$(mktemp -d "$out/.package.XXXXXX")
trap 'rm -rf "$stage"' EXIT
for variant in readonly password-edit; do
    set --
    [ "$variant" = readonly ] || set -- --features password-edit
    cargo build --locked --release --no-default-features --target-dir target/package --target x86_64-unknown-linux-gnu "$@"
    install -m 755 target/package/x86_64-unknown-linux-gnu/release/selio "$stage/selio"
    cp install.sh uninstall.sh i3-hotkeys.py file-portal.py selio.portal "$stage/"
    printf 'version=%s\ncommit=%s\nplatform=linux-x86_64\nvariant=%s\n' "$version" "$commit" "$variant" > "$stage/RELEASE.txt"
    name="selio-linux-x86_64-$variant.tar.gz"
    tar -czf "$stage/$name" -C "$stage" selio install.sh uninstall.sh i3-hotkeys.py file-portal.py selio.portal RELEASE.txt
    mv -f "$stage/$name" "$out/$name"
    printf '%s\n' "$out/$name"
done
# Each platform uploads into a private directory and exposes the pair atomically.
if [ "$upload" = yes ]; then
    remote=".build-v$version-$commit"
    incoming=$(ssh mygit "set -eu; cd ~/selio/releases; mkdir -p '$remote'; mktemp -d '$remote/.linux.XXXXXX'")
    case "$incoming" in "$remote/.linux."*) ;; *) exit 1 ;; esac
    case "$incoming" in *[!a-zA-Z0-9._/-]*) exit 1 ;; esac
    scp "$out/selio-linux-x86_64-readonly.tar.gz" "$out/selio-linux-x86_64-password-edit.tar.gz" "mygit:selio/releases/$incoming/"
    ssh mygit "set -eu; cd ~/selio/releases; test ! -e '$remote/linux'; mv -Tn '$incoming' '$remote/linux'; test ! -e '$incoming'"
    printf '%s\n' "Linux packages ready on mygit: $remote/linux"
fi
