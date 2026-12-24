#!/bin/sh
# Publish complete, immutable releases to the existing SSH server.
set -eu
cd "$(dirname "$0")/.."
[ -z "$(git status --porcelain)" ] || { echo 'Commit changes before publishing.' >&2; exit 1; }
version=$(sed -n 's/^version = "\([0-9][0-9.]*\)"$/\1/p' Cargo.toml)
case "$version" in ''|*[!0-9.]*) exit 1 ;; esac
commit=$(git rev-parse HEAD)
tag="v$version"
[ "$(git rev-parse "$tag^{commit}")" = "$commit" ] || {
    echo 'HEAD must match the release tag.' >&2; exit 1;
}
cd "dist/$tag"
set --
for platform in linux-x86_64 windows-x86_64; do
    for variant in readonly password-edit; do
        case "$platform" in
            linux-*) name="selio-$platform-$variant.tar.gz"; info=$(tar -xOzf "$name" RELEASE.txt) ;;
            windows-*) name="selio-$platform-$variant.zip"; info=$(unzip -p "$name" RELEASE.txt | tr -d '\r') ;;
        esac
        expected=$(printf 'version=%s\ncommit=%s\nplatform=%s\nvariant=%s\n' "$version" "$commit" "$platform" "$variant")
        [ "$info" = "$expected" ] || { echo "Wrong build metadata: $name" >&2; exit 1; }
        set -- "$@" "$name"
    done
done
sha256sum "$@" > SHA256SUMS
cat > latest.toml <<MANIFEST
version = "$version"
commit = "$commit"
directory = "$tag"
checksums = "SHA256SUMS"

[packages]
linux_readonly = "selio-linux-x86_64-readonly.tar.gz"
linux_password_edit = "selio-linux-x86_64-password-edit.tar.gz"
windows_readonly = "selio-windows-x86_64-readonly.zip"
windows_password_edit = "selio-windows-x86_64-password-edit.zip"
MANIFEST
# A private staging directory prevents an incomplete transfer becoming visible.
remote_stage=$(ssh mygit "cd ~/selio/releases && test ! -e '$tag' && mktemp -d '.incoming-$tag.XXXXXX'")
case "$remote_stage" in
    ".incoming-$tag."*) ;;
    *) echo 'Could not reserve remote staging directory.' >&2; exit 1 ;;
esac
case "$remote_stage" in *[!a-zA-Z0-9._-]*) exit 1 ;; esac
scp "$@" SHA256SUMS latest.toml "mygit:selio/releases/$remote_stage/"
# Check all transferred bytes before making the version and latest pointer visible.
# GNU mv -Tn avoids replacing an existing published version.
ssh mygit "set -eu; cd ~/selio/releases; (cd '$remote_stage' && sha256sum -c SHA256SUMS); test ! -e '$tag'; mv -Tn '$remote_stage' '$tag'; test ! -e '$remote_stage'; cp '$tag/latest.toml' '$remote_stage.toml'; mv -Tf '$remote_stage.toml' latest.toml"
printf '%s\n' "Published $tag on mygit."
