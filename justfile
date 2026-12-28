# Optional developer workflow; just >= 1.40.0.
set windows-shell := ["powershell.exe", "-NoProfile", "-Command"]

# List available commands without modifying the project.
default:
    @just --list

# Apply a downloaded patch, test and install the full variant.
patch file: _develop (_apply file)
    just test
    just install

# Apply a patch to the current checkout without switching branches or installing.
apply file: (_apply file)

# Switch to the development branch, pull and install tested changes.
sync: _develop
    git pull --ff-only
    just test
    just install

[linux]
test:
    cargo test --locked
    cargo test --locked --features password-edit
    sh tests/install-linux.sh

[windows]
test:
    cargo test --locked; exit $LASTEXITCODE
    cargo test --locked --features password-edit; exit $LASTEXITCODE

[linux]
build:
    cargo build --locked --release --no-default-features --features password-edit --target-dir target

[windows]
build:
    cargo build --locked --release --no-default-features --features password-edit --target-dir target; exit $LASTEXITCODE

[linux]
install: _primary
    sh install.sh --password-edit

[windows]
install: _primary
    powershell.exe -NoProfile -ExecutionPolicy Bypass -File ./install.ps1 -PasswordEdit

[linux]
install-readonly: _primary
    sh install.sh

[windows]
install-readonly: _primary
    powershell.exe -NoProfile -ExecutionPolicy Bypass -File ./install.ps1

# Review and test; stage tracked changes and explicitly staged new files.
commit message: _develop (_commit message)
    git push origin develop

# Promote a tested, version-bumped development commit to main.
promote: _clean _develop
    git pull --ff-only
    git switch main
    git pull --ff-only
    git merge --ff-only develop
    git push origin main

# Build and upload only this platform's two release packages.
release: _clean
    git switch main
    git pull --ff-only
    just _package

# Finalize explicitly after both native builders have uploaded.
publish: _primary
    ssh mygit '~/.bin/publish-selio'

_develop: _primary
    git switch develop

# Installation and publishing must never run from linked experimental worktrees.
[linux]
_primary:
    @test ! -f .git || { echo 'Use the primary checkout; linked worktrees may use apply, test and build.' >&2; exit 1; }

[windows]
_primary:
    @if (Test-Path -LiteralPath .git -PathType Leaf) { throw 'Use the primary checkout; linked worktrees may use apply, test and build.' }

[linux]
_clean: _primary
    @status=$(git status --porcelain) && test -z "$status" || { echo 'Commit changes first.' >&2; exit 1; }

[windows]
_clean: _primary
    @$status = git status --porcelain; if ($LASTEXITCODE -ne 0 -or $status) { throw 'Commit changes first.' }

[linux]
_apply $SELIO_PATCH:
    git apply --check -- "$SELIO_PATCH"
    git apply -- "$SELIO_PATCH"

[windows]
_apply $SELIO_PATCH:
    git apply --check -- $env:SELIO_PATCH
    git apply -- $env:SELIO_PATCH

[linux]
_commit $SELIO_MESSAGE:
    git diff --check
    git add -u
    git diff --cached --check
    git commit -m "$SELIO_MESSAGE"

[windows]
_commit $SELIO_MESSAGE:
    git diff --check
    git add -u
    git diff --cached --check
    git commit -m $env:SELIO_MESSAGE

[linux]
_package:
    sh release/package-linux.sh --upload

[windows]
_package:
    powershell.exe -NoProfile -ExecutionPolicy Bypass -File ./release/package-windows.ps1 -Upload
