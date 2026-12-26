# Optional developer workflow; just >= 1.40.0.
set windows-shell := ["powershell.exe", "-NoProfile", "-Command"]

# List available commands without modifying the project.
default:
    @just --list

# Apply a downloaded patch, test and install the full variant.
patch file: _develop (_apply file)
    just test
    just install

# Switch to the development branch, pull and install tested changes.
sync: _develop
    git pull --ff-only
    just test
    just install

test:
    cargo test --locked
    cargo test --locked --features password-edit

[linux]
install:
    sh install.sh --password-edit

[windows]
install:
    powershell.exe -NoProfile -ExecutionPolicy Bypass -File ./install.ps1 -PasswordEdit

[linux]
install-readonly:
    sh install.sh

[windows]
install-readonly:
    powershell.exe -NoProfile -ExecutionPolicy Bypass -File ./install.ps1

# Review git status/diff and test manually before committing.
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
publish:
    ssh mygit '~/.bin/publish-selio'

_develop:
    git switch develop

[linux]
_clean:
    @status=$(git status --porcelain) && test -z "$status" || { echo 'Commit changes first.' >&2; exit 1; }

[windows]
_clean:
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
    git add -A
    git diff --cached --check
    git commit -m "$SELIO_MESSAGE"

[windows]
_commit $SELIO_MESSAGE:
    git diff --check
    git add -A
    git diff --cached --check
    git commit -m $env:SELIO_MESSAGE

[linux]
_package:
    sh release/package-linux.sh --upload

[windows]
_package:
    powershell.exe -NoProfile -ExecutionPolicy Bypass -File ./release/package-windows.ps1 -Upload
