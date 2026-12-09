"""Install Koala's foreground-job key mappings as an iTerm2 dynamic profile."""
import base64
import hashlib
import json
import os
from pathlib import Path
import plistlib
import subprocess
import sys
import tempfile


SHIFT = 0x20000
CTRL = 0x40000
OPTION = 0x80000
COMMAND = 0x100000
PROFILE_GUID = "EEA2513C-0A51-4072-9EDB-5A7FD3117333"
RULES = ["&koala", "&koala *", "&*/koala", "&*/koala *"]


def shortcuts():
    # iTerm2 looks up the Cocoa character + modifier mask. Action 10 sends ESC
    # followed by Text. CSI u keeps Command/Shift/Option distinct in crossterm.
    bindings = {}

    def bind(character, modifiers, sequence):
        bindings[f"{character:#x}-{modifiers:#x}"] = {"Action": 10, "Text": sequence}

    bind(13, COMMAND, "[13;9u")   # submit immediately
    bind(13, SHIFT, "[13;2u")     # newline
    bind(ord("c"), COMMAND, "[99;9u")  # copy Koala selection
    for tab in (0x09, 0x19):     # Tab and Cocoa BackTab
        bind(tab, SHIFT, "[Z")

    # Cancel/copy, quit, newline, cursor down/up, details, history, save,
    # todos, clear history query, and clipboard paste (chat and setup).
    for key in "cdjnoprstuv":
        bind(ord(key), CTRL, f"[{ord(key)};5u")
    for key in "bv":             # side conversation, page up in the draft
        bind(ord(key), OPTION, f"[{ord(key)};3u")

    bind(0xf705, 0, "OQ")       # F2, provider/model setup
    bind(0xf729, 0, "[H")       # Home
    bind(0xf72b, 0, "[F")       # End
    bind(0xf72b, CTRL, "[1;5F") # follow the transcript
    bind(0xf72c, 0, "[5~")      # Page Up
    bind(0xf72d, 0, "[6~")      # Page Down
    return bindings


def configure(preferences, directory, revision, refresh=False):
    profiles = preferences.get("New Bookmarks", [])
    path = directory / "Koala.json"
    if path.is_symlink():
        raise ValueError(f"Expected a regular dynamic profile at {path}")
    try:
        original = path.read_text(encoding="utf-8")
    except FileNotFoundError:
        original = None
    if original is None:
        if refresh:
            return None
        profile = {"Name": "Koala", "Guid": PROFILE_GUID}
        document = {"Profiles": [profile]}
    else:
        document = json.loads(original)
        if refresh and "Koala Shortcut Revision" not in document:
            return None
        entries = document["Profiles"]
        if (len(entries) != 1 or entries[0].get("Name") != "Koala"
                or "&koala" not in entries[0].get("Bound Hosts", [])
                or not entries[0].get("Guid")):
            raise ValueError(f"{path} already contains another profile")
        profile = entries[0]

    parent_id = profile.get("Dynamic Profile Parent GUID") or preferences.get("Default Bookmark Guid")
    parent = next((p for p in profiles if p.get("Guid") == parent_id), None)
    if not parent:
        raise ValueError("Open iTerm2 and select a default profile, then run setup again")
    for other in profiles:
        if other.get("Guid") != profile["Guid"] and set(other.get("Bound Hosts", [])) & set(RULES):
            raise ValueError(f"Remove the Koala auto-switch rule from profile {other['Name']!r} before installing")

    # Keyboard Map is a profile-level override. Keep other shortcuts, including
    # customizations in an earlier Koala profile, when adding our mappings.
    keymap = dict(parent.get("Keyboard Map", {}))
    keymap.update(profile.get("Keyboard Map", {}))
    bindings = shortcuts()
    for key in list(keymap):
        # iTerm2 3.5+ can append a hardware key code to the legacy identifier.
        parts = key.split("-")
        if len(parts) == 3 and "-".join(parts[:2]) in bindings:
            del keymap[key]
    keymap.update(bindings)
    profile["Dynamic Profile Parent GUID"] = parent_id
    profile["Keyboard Map"] = keymap
    profile["Bound Hosts"] = list(dict.fromkeys(profile.get("Bound Hosts", []) + RULES))

    document["Koala Shortcut Revision"] = revision
    directory.mkdir(parents=True, exist_ok=True)
    content = json.dumps(document, ensure_ascii=False, indent=2) + "\n"
    if content == original:
        return path
    temp = tempfile.NamedTemporaryFile(dir=directory, prefix=".koala-", delete=False)
    try:
        with temp:
            temp.write(content.encode())
        os.replace(temp.name, path)
    finally:
        Path(temp.name).unlink(missing_ok=True)
    return path


def main():
    if sys.platform != "darwin":
        sys.exit("iTerm2 profile setup requires macOS")
    exported = subprocess.run(["/usr/bin/defaults", "export", "com.googlecode.iterm2", "-"],
                              capture_output=True, check=True)
    prefs = plistlib.loads(exported.stdout)
    directory = Path.home() / "Library/Application Support/iTerm2/DynamicProfiles"
    # The binary embeds this file and passes its digest. Computing the same
    # digest also lets a source checkout run the installer directly.
    revision = (sys.argv[1] if len(sys.argv) > 1 else
                base64.b64encode(hashlib.sha256(Path(__file__).read_bytes()).digest()).decode())
    refresh = "--refresh" in sys.argv[2:]
    path = configure(prefs, directory, revision, refresh)
    if not refresh:
        print(f"Koala iTerm2 profile: {path}")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, TypeError, subprocess.CalledProcessError) as error:
        sys.exit(f"Could not configure iTerm2: {error}")
