"""Pure helper tests; do not activate or configure the desktop portal."""
import importlib.util
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("file_portal", Path(__file__).resolve().parents[1] / "file-portal.py")
portal = importlib.util.module_from_spec(spec)
spec.loader.exec_module(portal)


class PortalTest(unittest.TestCase):
    def test_supported(self):
        self.assertTrue(portal.supported({"multiple": True}))
        self.assertTrue(portal.supported({"filters": [("All files", [(0, "*")])]}))
        self.assertFalse(portal.supported({"directory": True}))
        self.assertFalse(portal.supported({"filters": [("PDF", [(0, "*.pdf")])]}))
        self.assertFalse(portal.supported({"choices": ["choice"]}))
        self.assertFalse(portal.supported({"future_option": True}))

    def test_picker_does_not_inherit_last_browser_upload_folder(self):
        with tempfile.TemporaryDirectory() as temp:
            home = Path(temp)
            share = home / "wymiana"
            share.mkdir()
            with patch.object(portal, "HOME", home):
                args = portal.picker_command({"current_folder": bytes(str(share), "utf-8") + b"\0"})
                self.assertEqual(args[1:], ["pick", "--single", "--", str(home)])
                args = portal.picker_command({"multiple": True, "current_folder": b"/mnt/wymiana\0"})
                self.assertEqual(args[1:], ["pick", "--", str(home)])
                self.assertEqual(portal.picker_command({})[-1], str(home))

    def test_config_preserves_other_choices(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp)
            def descriptor(name, interfaces):
                (path / (name + ".portal")).write_text(
                    "[portal]\nDBusName=org.example." + name +
                    "\nInterfaces=" + ";".join(interfaces) + ";\n")
            descriptor("gtk", [portal.IFACE, "org.freedesktop.impl.portal.Settings"])
            descriptor("selio", [portal.IFACE])
            descriptor("gnome-keyring", ["org.freedesktop.impl.portal.Secret"])
            with patch.object(portal, "DESCRIPTOR", path / "selio.portal"):
                data = portal.managed_config(None)
                self.assertIn(b"org.freedesktop.impl.portal.FileChooser=selio;gtk", data)
                self.assertNotIn(b"default=", data)
                self.assertNotIn(b"Secret=", data)
                original = (b"[preferred]\ndefault=gtk\n"
                            b"org.freedesktop.impl.portal.Settings=gtk\n"
                            b"org.freedesktop.impl.portal.Secret=gnome-keyring\n")
                data = portal.managed_config(original)
                self.assertIn(b"org.freedesktop.impl.portal.Settings=gtk", data)
                self.assertIn(b"org.freedesktop.impl.portal.Secret=gnome-keyring", data)
                self.assertIn(b"default=gtk", data)
                self.assertIn(b"org.freedesktop.impl.portal.FileChooser=selio;gtk", data)
                with self.assertRaises(RuntimeError):
                    portal.managed_config(b"[preferred]\ndefault=kde\n")
                descriptor("wlr", ["org.freedesktop.impl.portal.ScreenCast"])
                self.assertNotIn(b"default=", portal.managed_config(None))
                descriptor("kde", [portal.IFACE])
                with self.assertRaises(RuntimeError):
                    portal.managed_config(None)
                with self.assertRaises(RuntimeError):
                    portal.managed_config(b"[preferred]\ndefault=*\n")
                self.assertIn(b"default=gtk", portal.managed_config(original))

    def test_backup_exact_bytes(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "config"
            original = b"# comment\n[preferred]\ndefault=gtk\n"
            portal.write(path, original)
            self.assertEqual(portal.read(path), original)
            self.assertEqual(portal.decode(portal.encode(original)), original)
            portal.write(path, None)
            self.assertFalse(path.exists())


if __name__ == "__main__":
    unittest.main()
