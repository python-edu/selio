#!/usr/bin/env python3
"""Manage the two Selio i3 shortcuts, including active included files."""
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
import tempfile

MODES = {"a": "apps", "d": "windows"}
ROFI = re.compile(r'^\s*bindsym\s+\$mod\+[ad]\s+exec\s+(?:--no-startup-id\s+)?(?:/usr/bin/)?rofi\s+-show\s+(?:drun|window)\s*$', re.I)
BIND = re.compile(r'^\s*bindsym\s+\$mod\+([ad])\s+', re.I)


def message(text):
    print("Selio i3: " + text)


def ipc(*args):
    return json.loads(subprocess.run(["i3-msg", "-r", *args], capture_output=True,
                                     text=True, timeout=5, check=True).stdout)


def active():
    try:
        version = ipc("-t", "get_version")
        main = version["loaded_config_file_name"]
        includes = version.get("included_config_file_names")
        # An older IPC response cannot identify the included files safely.
        if includes is None:
            if re.search(r"(?m)^\s*include\s", Path(main).read_text()):
                raise ValueError("i3 does not report active include files; skipping shortcuts")
            includes = []
        return [Path(p) for p in dict.fromkeys([main, *includes])]
    except (OSError, subprocess.SubprocessError, KeyError, json.JSONDecodeError):
        return []


def safe(path):
    if not path.is_absolute() or path.is_symlink():
        raise ValueError("not a regular user configuration: " + str(path))
    resolved = path.resolve(strict=True)
    resolved.relative_to(Path.home().resolve())
    info = resolved.stat()
    if not stat.S_ISREG(info.st_mode) or info.st_uid != os.getuid():
        raise ValueError("not a user-owned configuration: " + str(path))
    return resolved


def atomic(path, data, mode):
    fd, name = tempfile.mkstemp(prefix=".selio-", dir=path.parent)
    try:
        with os.fdopen(fd, "wb") as stream:
            stream.write(data)
            stream.flush()
            os.fsync(stream.fileno())
            os.fchmod(stream.fileno(), mode)
        os.replace(name, path)
    finally:
        if os.path.exists(name):
            os.unlink(name)


def binding(key):
    return "bindsym $mod+" + key + " exec --no-startup-id ~/.local/bin/selio " + MODES[key]


def plan(configs):
    """Only replace exact, simple Rofi shortcuts; never replace other commands."""
    texts = {p: p.read_bytes().decode("utf-8") for p in configs}
    baseline = texts.copy()
    candidates = {key: [] for key in MODES}
    for path, text in texts.items():
        depth = 0
        for line in text.splitlines(keepends=True):
            body = line.strip()
            if not body or body.startswith("#"):
                continue
            if re.match(r"^(mode|bar|colors)\b.*\{\s*(?:#.*)?$", body):
                depth += 1
                continue
            if re.match(r"^\}\s*(?:#.*)?$", body):
                depth = max(0, depth - 1)
                continue
            if depth:
                continue
            match = BIND.match(line)
            if match:
                candidates[match[1].lower()].append((path, line))
    changes = []
    for key, matches in candidates.items():
        if len(matches) > 1:
            raise ValueError("multiple Mod+" + key + " bindings; no changes made")
        new = binding(key)
        if matches:
            path, old = matches[0]
            if old.strip() == new:
                continue
            if not ROFI.fullmatch(old.rstrip("\r\n")):
                raise ValueError("Mod+" + key + " is used by another command; no changes made")
            # Refuse ambiguous substring replacement, including an identical nested-mode line.
            if texts[path].count(old) != 1:
                raise ValueError("ambiguous binding; no changes made")
            ending = old[len(old.rstrip("\r\n")):]
            replacement = new + ending
            texts[path] = texts[path].replace(old, replacement, 1)
            changes.append({"path": str(path), "old": old, "new": replacement})
        else:
            main = configs[0]
            # Require a known symbolic modifier before adding fresh entries.
            if not any(re.search(r"(?m)^\s*set\s+\$mod\s+Mod[1-5]\s*$", t) for t in texts.values()):
                raise ValueError("cannot identify $mod; no changes made")
            before = "" if texts[main].endswith("\n") or not texts[main] else "\n"
            replacement = before + new + "\n"
            texts[main] += replacement
            changes.append({"path": str(main), "old": "", "new": replacement})
    return texts, changes, baseline


def restore(changes):
    texts = {}
    baseline = {}
    for item in reversed(changes):
        path = safe(Path(item["path"]))
        if path not in baseline:
            baseline[path] = path.read_bytes().decode("utf-8")
        text = texts.get(path, baseline[path])
        new, old = item["new"], item["old"]
        if not new or text.count(new) != 1:
            raise ValueError("managed shortcut was edited; restore it manually: " + str(path))
        texts[path] = text.replace(new, old, 1)
    return texts, baseline


def validate(main):
    result = subprocess.run(["i3", "-C", "-c", str(main)], capture_output=True,
                            timeout=15, cwd=main.parent)
    if result.returncode or b"ERROR:" in result.stdout + result.stderr:
        raise ValueError("i3 rejected the configuration")


def reload_i3():
    replies = ipc("reload")
    if not replies or not all(reply.get("success") for reply in replies):
        raise ValueError("i3 reload failed")


def apply(main, texts, baseline):
    originals = {}
    for path, text in texts.items():
        old, new = baseline[path].encode("utf-8"), text.encode("utf-8")
        if path.read_bytes() != old:
            raise ValueError("configuration changed during installation")
        if old != new:
            originals[path] = (old, new, stat.S_IMODE(path.stat().st_mode))
    if not originals:
        return
    if main is not None:
        validate(main)
    written = []
    try:
        for path, (old, new, mode) in originals.items():
            if path.read_bytes() != old:
                raise ValueError("configuration changed during installation")
            fd, backup = tempfile.mkstemp(prefix=".selio-i3-backup-", suffix=".bak", dir=path.parent)
            with os.fdopen(fd, "wb") as stream:
                stream.write(old)
                os.fchmod(stream.fileno(), mode)
            message("backup: " + backup)
            atomic(path, new, mode)
            written.append(path)
        # Validate the actual active root with its actual include paths.
        if main is not None:
            validate(main)
            reload_i3()
    except Exception:
        for path in reversed(written):
            old, new, mode = originals[path]
            if path.read_bytes() == new:
                atomic(path, old, mode)
        if main is not None:
            try:
                reload_i3()
            except Exception:
                pass
        raise


def main(action):
    record = Path(os.environ.get("XDG_CONFIG_HOME") or Path.home() / ".config") / "selio" / "i3-hotkeys.json"
    if record.is_symlink():
        raise ValueError("shortcut state is a symlink")
    configs = active()
    if action == "install":
        if not configs:
            return
        configs = [safe(p) for p in configs]
        if record.exists():
            changes = json.loads(record.read_text(encoding="utf-8"))
            if not all(Path(i["path"]) in configs for i in changes):
                raise ValueError("previously managed config is not active")
            restore(changes)  # Verify prior managed lines, don't overwrite user edits.
            message("Mod+A / Mod+D already configured.")
            return
        texts, changes, baseline = plan(configs)
        if not changes:
            message("Mod+A / Mod+D already configured.")
            return
        record.parent.mkdir(parents=True, exist_ok=True)
        atomic(record, json.dumps(changes, ensure_ascii=False).encode("utf-8"), 0o600)
        try:
            apply(configs[0], texts, baseline)
        except Exception:
            record.unlink(missing_ok=True)
            raise
        message("Mod+A opens Applications; Mod+D opens Running apps.")
    elif record.is_file():
        changes = json.loads(record.read_text(encoding="utf-8"))
        texts, baseline = restore(changes)
        root = safe(configs[0]) if configs and all(p in configs for p in texts) else None
        apply(root, texts, baseline)
        record.unlink()
        message("Previous shortcuts restored.")


if __name__ == "__main__":
    try:
        if len(sys.argv) != 2 or sys.argv[1] not in ("install", "uninstall"):
            raise ValueError("expected install or uninstall")
        main(sys.argv[1])
    except (OSError, ValueError, subprocess.SubprocessError, TypeError, KeyError) as error:
        message(str(error))
        sys.exit(1)
