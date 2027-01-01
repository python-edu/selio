#!/usr/bin/python3
"""Opt-in XDG FileChooser backend for Debian/i3 with the GTK fallback."""
import base64
import configparser
import fcntl
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from urllib.parse import quote_from_bytes

NAME = "org.freedesktop.impl.portal.desktop.selio"
FRONT = "org.freedesktop.portal.Desktop"
GTK = "org.freedesktop.impl.portal.desktop.gtk"
IFACE = "org.freedesktop.impl.portal.FileChooser"
REQUEST = "org.freedesktop.impl.portal.Request"
OBJECT = "/org/freedesktop/portal/desktop"
HOME = Path.home()
CONFIG = Path(os.environ.get("XDG_CONFIG_HOME") or HOME / ".config")
DATA = Path(os.environ.get("XDG_DATA_HOME") or HOME / ".local/share")
STATE = CONFIG / "selio/file-portal-state.json"
SERVICE = DATA / "dbus-1/services" / (NAME + ".service")
DESCRIPTOR = Path("/usr/share/xdg-desktop-portal/portals/selio.portal")
BINARY = HOME / ".local/bin/selio"


def read(path):
    if path.is_symlink():
        raise RuntimeError(f"Refusing symbolic link: {path}")
    return path.read_bytes() if path.exists() else None


def write(path, data):
    if data is None:
        path.unlink(missing_ok=True)
        return
    path.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as out:
        tmp = Path(out.name)
        try:
            out.write(data)
            out.flush()
            os.fsync(out.fileno())
            os.replace(tmp, path)
        finally:
            tmp.unlink(missing_ok=True)


def encode(data):
    return None if data is None else base64.b64encode(data).decode("ascii")


def decode(data):
    return None if data is None else base64.b64decode(data)


def restart():
    subprocess.run(["systemctl", "--user", "restart", "xdg-desktop-portal.service"],
                   check=True, timeout=20)


def effective_config():
    # Match the portal's desktop-specific-before-generic lookup per directory.
    config_dirs = os.environ.get("XDG_CONFIG_DIRS") or "/etc/xdg"
    data_dirs = os.environ.get("XDG_DATA_DIRS") or "/usr/local/share:/usr/share"
    roots = [CONFIG, *map(Path, config_dirs.split(":")), Path("/etc"),
             DATA, *map(Path, data_dirs.split(":"))]
    for root in roots:
        for name in ("i3-portals.conf", "portals.conf"):
            path = root / "xdg-desktop-portal" / name
            if path.is_file():
                return path.read_bytes()
    return None


def managed_config(original):
    parser = configparser.ConfigParser(interpolation=None, strict=True)
    parser.optionxform = str
    if original is not None:
        parser.read_string(original.decode("utf-8"))
    if not parser.has_section("preferred"):
        parser.add_section("preferred")
    preferred = parser["preferred"]
    # Discover actual FileChooser implementations, not unrelated portal
    # services such as gnome-keyring (Secret) or a screencast backend.
    choosers = set()
    for path in DESCRIPTOR.parent.glob("*.portal"):
        descriptor = configparser.ConfigParser(interpolation=None)
        descriptor.optionxform = str
        descriptor.read_string(path.read_text(encoding="utf-8"))
        interfaces = descriptor.get("portal", "Interfaces", fallback="").split(";")
        if IFACE in interfaces:
            choosers.add(path.stem)
    if "gtk" not in choosers:
        raise RuntimeError("The GTK FileChooser backend is unavailable.")
    prior = preferred.get(IFACE, preferred.get("default"))
    if prior is not None and prior.rstrip(";") not in ("gtk", "*"):
        raise RuntimeError("The existing file chooser is not GTK; no changes made.")
    if (prior is None or prior.rstrip(";") == "*") and choosers - {"gtk", "selio"}:
        raise RuntimeError("File chooser backend is ambiguous; no changes made.")
    # No default=gtk insertion: interfaces with no existing configured
    # preference must retain XDG portal's legacy per-interface selection.
    # In particular, never route Secret to GTK or change any other choice.
    preferred[IFACE] = "selio;gtk"
    import io
    out = io.StringIO()
    parser.write(out, space_around_delimiters=False)
    return out.getvalue().encode("utf-8")


def change(enable):
    if not enable and not STATE.exists():
        return
    STATE.parent.mkdir(parents=True, exist_ok=True)
    with (STATE.parent / "file-portal.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        if STATE.exists():
            state = json.loads(STATE.read_text())
            target = Path(state["target"])
            if read(target) != decode(state["managed"]) or read(SERVICE) != decode(state["service"]):
                raise RuntimeError("Portal configuration has changed; backup retained in " + str(STATE))
            if enable:
                restart()
                return
            write(target, decode(state["original"]))
            try:
                write(SERVICE, decode(state["original_service"]))
                restart()
            except Exception:
                write(target, decode(state["managed"]))
                write(SERVICE, decode(state["service"]))
                try:
                    restart()
                except Exception:
                    pass
                raise
            STATE.unlink()
            return
        if not enable:
            return
        if os.environ.get("XDG_CURRENT_DESKTOP", "").lower() != "i3":
            raise RuntimeError("This pilot is limited to the audited i3 desktop.")
        import dbus  # Check the system dependencies before changing anything.
        from gi.repository import GLib
        if not DESCRIPTOR.is_file() or not (DESCRIPTOR.parent / "gtk.portal").is_file():
            raise RuntimeError("Install the Selio portal descriptor and GTK portal first.")
        if not BINARY.is_file():
            raise RuntimeError("Install Selio first.")
        target = CONFIG / "xdg-desktop-portal/i3-portals.conf"
        original, original_service = read(target), read(SERVICE)
        if original_service is not None:
            raise RuntimeError("Unexpected existing Selio D-Bus service; no changes made.")
        managed = managed_config(effective_config())
        script = str(Path(__file__).resolve())
        if any(c in script for c in '\n\r"\\'):
            raise RuntimeError("Unsupported installation path.")
        service = (f"[D-BUS Service]\nName={NAME}\n"
                   f'Exec=/usr/bin/python3 "{script}" serve\n').encode()
        state = dict(target=str(target), original=encode(original),
                     original_service=encode(original_service),
                     managed=encode(managed), service=encode(service))
        write(STATE, json.dumps(state).encode())
        try:
            write(SERVICE, service)
            write(target, managed)
            restart()
        except Exception:
            write(target, original)
            write(SERVICE, original_service)
            STATE.unlink(missing_ok=True)
            try:
                restart()
            except Exception:
                pass
            raise


def supported(options):
    # Delegate anything the current picker cannot faithfully represent.
    if options.get("directory", False) or options.get("choices"):
        return False
    if set(options) - {"multiple", "modal", "directory", "current_folder",
                       "filters", "current_filter", "choices", "accept_label"}:
        return False
    if options.get("accept_label") not in (None, "", "Open", "_Open"):
        return False
    filters = options.get("filters", [])
    trivial = lambda f: len(f[1]) == 1 and int(f[1][0][0]) == 0 and str(f[1][0][1]) == "*"
    return (not filters or (len(filters) == 1 and trivial(filters[0]))) and (
        "current_filter" not in options or trivial(options["current_filter"]))


def picker_command(options):
    # The portal's current_folder may be Chromium's last upload directory.
    # Selio's global searchable Files tab always starts at home; an explicit
    # CLI pick or Files scope is not affected by this portal-only policy.
    args = [str(BINARY), "pick"]
    if not options.get("multiple", False):
        args.append("--single")
    return args + ["--", str(HOME)]


def serve():
    import dbus
    import dbus.service
    from dbus.mainloop.glib import DBusGMainLoop
    from gi.repository import GLib
    DBusGMainLoop(set_as_default=True)
    bus = dbus.SessionBus()
    name = dbus.service.BusName(NAME, bus=bus, do_not_queue=True)
    requests = {}

    def authorized(sender):
        if sender != bus.get_name_owner(FRONT):
            raise dbus.exceptions.DBusException("Only desktop portal may call this backend",
                                               name="org.freedesktop.DBus.Error.AccessDenied")

    class Pending(dbus.service.Object):
        def __init__(self, handle, reply):
            super().__init__(name, handle)
            self.handle, self.reply = handle, reply
            self.child = self.output = None
            self.delegated = self.closed = self.finished = False
            requests[handle] = self

        def finish(self, code, result=None):
            if self.finished:
                return
            self.finished = True
            if self.output:
                self.output.close()
            requests.pop(self.handle, None)
            self.remove_from_connection()
            self.reply(dbus.UInt32(code), dbus.Dictionary(result or {}, signature="sv"))

        @dbus.service.method(REQUEST, in_signature="", out_signature="", sender_keyword="sender")
        def Close(self, sender=None):
            authorized(sender)
            self.closed = True
            if self.child and self.child.poll() is None:
                self.child.kill()
            elif self.delegated:
                bus.get_object(GTK, self.handle, introspect=False).Close(
                    dbus_interface=REQUEST, reply_handler=lambda: None,
                    error_handler=lambda _: None)
            else:
                self.finish(1)

        def delegate(self, method, args):
            self.delegated = True
            proxy = bus.get_object(GTK, OBJECT, introspect=False)
            try:
                proxy.get_dbus_method(method, IFACE)(
                    *args, reply_handler=lambda code, result: self.finish(code, result),
                    error_handler=lambda _: self.finish(2), timeout=3600)
            except dbus.DBusException:
                self.finish(2)

        def fallback(self, args):
            if self.output:
                self.output.close()
                self.output = None
            self.child = None
            self.delegate("OpenFile", args)

        def poll(self, options, args):
            status = self.child.poll()
            if status is None:
                return True
            if self.closed:
                self.finish(1)
            elif status:
                self.fallback(args)
            else:
                self.output.seek(0)
                data = self.output.read(8 * 1024 * 1024 + 1)
                if not data:
                    self.finish(1)
                elif len(data) > 8 * 1024 * 1024 or not data.endswith(b"\0"):
                    self.finish(2)
                else:
                    paths = data[:-1].split(b"\0")
                    if (not options.get("multiple", False) and len(paths) != 1) or not all(
                            os.path.isabs(p) and os.path.isfile(p) for p in paths):
                        self.finish(2)
                    else:
                        result = {"uris": dbus.Array(
                            ["file://" + quote_from_bytes(p, safe="/") for p in paths], signature="s")}
                        if "current_filter" in options:
                            result["current_filter"] = options["current_filter"]
                        elif options.get("filters"):
                            result["current_filter"] = options["filters"][0]
                        self.finish(0, result)
            return False

        def pick(self, options, call_args):
            args = picker_command(options)
            try:
                self.output = tempfile.TemporaryFile()
                self.child = subprocess.Popen(args,
                    stdin=subprocess.DEVNULL, stdout=self.output, stderr=subprocess.DEVNULL)
            except OSError:
                self.fallback(call_args)
                return
            GLib.timeout_add(75, self.poll, options, call_args)

    class Portal(dbus.service.Object):
        @dbus.service.method("org.freedesktop.DBus.Properties", in_signature="ss", out_signature="v")
        def Get(self, interface, prop):
            if interface == IFACE and prop == "version":
                return dbus.UInt32(4)
            raise dbus.DBusException("Unknown property", name="org.freedesktop.DBus.Error.UnknownProperty")

        @dbus.service.method("org.freedesktop.DBus.Properties", in_signature="s", out_signature="a{sv}")
        def GetAll(self, interface):
            return {"version": dbus.UInt32(4)} if interface == IFACE else {}

        def dispatch(self, method, handle, app, parent, title, options, reply, sender):
            authorized(sender)
            req = Pending(handle, reply)
            if method == "OpenFile" and supported(options):
                req.pick(options, (handle, app, parent, title, options))
            else:
                req.delegate(method, (handle, app, parent, title, options))

        @dbus.service.method(IFACE, in_signature="osssa{sv}", out_signature="ua{sv}",
                             async_callbacks=("reply", "error"), sender_keyword="sender")
        def OpenFile(self, handle, app, parent, title, options, reply, error, sender=None):
            self.dispatch("OpenFile", handle, app, parent, title, options, reply, sender)

        @dbus.service.method(IFACE, in_signature="osssa{sv}", out_signature="ua{sv}",
                             async_callbacks=("reply", "error"), sender_keyword="sender")
        def SaveFile(self, handle, app, parent, title, options, reply, error, sender=None):
            self.dispatch("SaveFile", handle, app, parent, title, options, reply, sender)

        @dbus.service.method(IFACE, in_signature="osssa{sv}", out_signature="ua{sv}",
                             async_callbacks=("reply", "error"), sender_keyword="sender")
        def SaveFiles(self, handle, app, parent, title, options, reply, error, sender=None):
            self.dispatch("SaveFiles", handle, app, parent, title, options, reply, sender)

    portal = Portal(name, OBJECT)
    loop = GLib.MainLoop()

    def front_changed(owner):
        if not owner:
            for req in list(requests.values()):
                if req.child and req.child.poll() is None:
                    req.child.kill()
            loop.quit()

    bus.watch_name_owner(FRONT, front_changed)
    try:
        loop.run()
    finally:
        for req in list(requests.values()):
            if req.child and req.child.poll() is None:
                req.child.kill()


if __name__ == "__main__":
    try:
        if len(sys.argv) != 2 or sys.argv[1] not in ("enable", "disable", "serve"):
            raise RuntimeError("Usage: file-portal.py enable|disable|serve")
        if sys.argv[1] == "serve":
            serve()
        else:
            change(sys.argv[1] == "enable")
    except Exception as exc:
        print(f"Selio portal: {exc}", file=sys.stderr)
        sys.exit(1)
