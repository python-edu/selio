#!/bin/sh
# Run as mygit on debserver. Complete the current main release and publish HTTP.
set -eu
[ "$#" -eq 0 ] || { echo 'Usage: publish-selio' >&2; exit 2; }
repo="$HOME/selio/selio.git"
cd "$HOME/selio/releases"
exec 9>.publish-selio.lock
flock -n 9 || { echo 'Publication already running.' >&2; exit 1; }

commit=$(git --git-dir="$repo" rev-parse --verify 'refs/heads/main^{commit}')
version=$(git --git-dir="$repo" show "$commit:Cargo.toml" | sed -n 's/^version = "\([0-9][0-9.]*\)"$/\1/p')
printf '%s\n' "$version" | grep -Eq '^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$' || exit 1
tag="v$version"
source=".build-$tag-$commit"
# Refuse to move the distribution pointer backwards.
if [ -f latest.toml ]; then
    old=$(sed -n 's/^version = "\([0-9][0-9.]*\)"$/\1/p' latest.toml)
    [ -n "$old" ] && [ "$(printf '%s\n' "$old" "$version" | sort -V | tail -n 1)" = "$version" ] || {
        echo 'Latest manifest is invalid or newer than main.' >&2; exit 1;
    }
fi
if git --git-dir="$repo" show-ref --verify --quiet "refs/tags/$tag"; then
    [ "$(git --git-dir="$repo" rev-parse "$tag^{commit}")" = "$commit" ] || {
        echo 'Release tag belongs to another commit.' >&2; exit 1;
    }
fi

tmp=$(mktemp -d ".finalize-$tag.XXXXXX")
trap 'rm -rf -- "$tmp"' EXIT
cat > "$tmp/latest.toml" <<MANIFEST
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
if [ -e "$tag" ] || [ -L "$tag" ]; then
    # A previous invocation may have completed preparation but failed HTTP publication.
    [ -d "$tag" ] && [ ! -L "$tag" ] && cmp -s "$tmp/latest.toml" "$tag/latest.toml" || {
        echo 'Existing release has different metadata; choose a new version.' >&2; exit 1;
    }
    input="$tag"
    mode=resume
else
    [ -d "$source/linux" ] && [ -d "$source/windows" ] || {
        echo "Missing Linux or Windows packages for $tag commit $commit." >&2; exit 1;
    }
    input="$source"
    mode=prepare
fi
set --
for platform in linux-x86_64 windows-x86_64; do
    for variant in readonly password-edit; do
        case "$platform" in
            linux-*) name="selio-$platform-$variant.tar.gz"; folder=linux ;;
            windows-*) name="selio-$platform-$variant.zip"; folder=windows ;;
        esac
        path="$input/$name"
        [ "$mode" != prepare ] || path="$input/$folder/$name"
        [ -f "$path" ] && [ ! -L "$path" ] || { echo "Missing package: $name" >&2; exit 1; }
        case "$platform" in
            linux-*) tar -tzf "$path" >/dev/null; info=$(tar -xOzf "$path" RELEASE.txt) ;;
            windows-*) unzip -tq "$path" >/dev/null; info=$(unzip -p "$path" RELEASE.txt | tr -d '\r') ;;
        esac
        expected=$(printf 'version=%s\ncommit=%s\nplatform=%s\nvariant=%s\n' "$version" "$commit" "$platform" "$variant")
        [ "$info" = "$expected" ] || { echo "Wrong build metadata: $name" >&2; exit 1; }
        if [ "$mode" = prepare ]; then cp -- "$path" "$tmp/$name"; fi
        set -- "$@" "$name"
    done
done
if [ "$mode" = prepare ]; then
    (cd "$tmp" && sha256sum "$@" > SHA256SUMS && sha256sum -c SHA256SUMS)
else
    (cd "$tag" && sha256sum "$@") > "$tmp/SHA256SUMS"
    cmp -s "$tmp/SHA256SUMS" "$tag/SHA256SUMS" || { echo 'Existing release checksum mismatch.' >&2; exit 1; }
fi
# Check the repository again before promoting; the release must still be main.
[ "$(git --git-dir="$repo" rev-parse --verify 'refs/heads/main^{commit}')" = "$commit" ] || exit 1
if ! git --git-dir="$repo" show-ref --verify --quiet "refs/tags/$tag"; then
    git --git-dir="$repo" tag -a "$tag" "$commit" -m "Selio $tag"
fi
[ "$(git --git-dir="$repo" rev-parse "$tag^{commit}")" = "$commit" ] || exit 1
if [ "$mode" = prepare ]; then
    mv -Tn "$tmp" "$tag"
    [ ! -e "$tmp" ] || exit 1
fi
# Keep the pointer change atomic, even if a previous publication was interrupted.
pointer=$(mktemp ".latest-$tag.XXXXXX")
cp "$tag/latest.toml" "$pointer"
mv -Tf "$pointer" latest.toml
"$HOME/.bin/publish-release" selio
# Do not delete staging unless the existing publisher succeeded.
if [ -d "$source" ]; then rm -rf -- "$source"; fi
printf '%s\n' "Selio $tag published from $commit."
