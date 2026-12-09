import json
from pathlib import Path
import runpy
import tempfile
import unittest

installer = runpy.run_path(str(Path(__file__).resolve().parents[1] / "scripts/setup-iterm2.py"))
configure = installer["configure"]


class ProfileTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.directory = Path(tmp.name)
        self.parent = {"Guid": "default", "Name": "Default", "Keyboard Map": {
            "0x61-0x100000": {"Action": 11, "Text": "0x01"},
            "0xd-0x100000-0x24": {"Action": 1, "Text": ""},
        }}
        self.prefs = {"Default Bookmark Guid": "default", "New Bookmarks": [self.parent]}
        self.path = self.directory / "Koala.json"

    def test_install_and_repeat(self):
        self.assertEqual(configure(self.prefs, self.directory, "current"), self.path)
        profile, = json.loads(self.path.read_text())["Profiles"]
        keys = profile["Keyboard Map"]
        self.assertEqual(profile["Dynamic Profile Parent GUID"], "default")
        self.assertIn("&koala", profile["Bound Hosts"])
        self.assertIn("&*/koala *", profile["Bound Hosts"])
        self.assertEqual(keys["0xd-0x100000"], {"Action": 10, "Text": "[13;9u"})
        self.assertNotIn("0xd-0x100000-0x24", keys)
        self.assertIn("0x61-0x100000", keys)
        self.assertNotIn("0xd-0x100000", self.parent["Keyboard Map"])
        original = self.path.stat()
        configure(self.prefs, self.directory, "current")
        self.assertEqual(self.path.stat().st_ino, original.st_ino)

    def test_upgrades_existing_keymap_without_changing_its_identity(self):
        original = {"Guid": "old-guid", "Name": "Koala", "Bound Hosts": ["&koala"],
                    "Dynamic Profile Parent GUID": "default", "Badge Text": "custom",
                    "Keyboard Map": {"0x62-0x100000": {"Action": 1, "Text": ""}}}
        self.path.write_text(json.dumps({"Profiles": [original]}))
        self.prefs["New Bookmarks"].append(original)
        configure(self.prefs, self.directory, "current")
        profile, = json.loads(self.path.read_text())["Profiles"]
        self.assertEqual(profile["Guid"], "old-guid")
        self.assertEqual(profile["Badge Text"], "custom")
        self.assertIn("0x62-0x100000", profile["Keyboard Map"])
        self.assertEqual(profile["Keyboard Map"]["0xd-0x20000"]["Text"], "[13;2u")

    def test_refresh_requires_opt_in_and_preserves_identity(self):
        self.assertIsNone(configure(self.prefs, self.directory, "next", refresh=True))
        self.assertFalse(self.path.exists())
        configure(self.prefs, self.directory, "initial")
        first = json.loads(self.path.read_text())
        configure(self.prefs, self.directory, "next", refresh=True)
        updated = json.loads(self.path.read_text())
        self.assertEqual(updated["Koala Shortcut Revision"], "next")
        self.assertEqual(first["Profiles"], updated["Profiles"])
        del first["Koala Shortcut Revision"]
        self.path.write_text(json.dumps(first))
        self.assertIsNone(configure(self.prefs, self.directory, "next", refresh=True))
        self.assertEqual(json.loads(self.path.read_text()), first)

    def test_conflicts_leave_user_configuration_intact(self):
        self.parent["Bound Hosts"] = ["&koala"]
        with self.assertRaisesRegex(ValueError, "auto-switch rule"):
            configure(self.prefs, self.directory, "current")
        self.assertFalse(self.path.exists())
        original = '{"Profiles": [{"Name": "User profile"}]}'
        self.path.write_text(original)
        with self.assertRaisesRegex(ValueError, "another profile"):
            configure(self.prefs, self.directory, "current")
        self.assertEqual(self.path.read_text(), original)


if __name__ == "__main__":
    unittest.main()
