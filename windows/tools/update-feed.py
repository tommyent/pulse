#!/usr/bin/env python3
"""Writes the feed that installed copies of Pulse for Windows read for a new version (core/src/updates.rs).

    windows/tools/update-feed.py <Pulse-Windows-X.Y.Z-Setup.exe> <release notes .md> <feed to write>

Runs on the Mac whose Keychain holds the update key, after Sparkle's tools are in .build (package.sh fetches them).
Publish the Setup file on its GitHub release first, then the feed as windows-update.json on the site: a feed that names a
file nobody can download yet shows an error to everyone who checks.
"""

import base64
import json
import pathlib
import re
import subprocess
import sys
import tempfile

ACCOUNT = "io.github.tommyent.pulse.windows"
ROOT = pathlib.Path(__file__).resolve().parents[2]
SPARKLE = ROOT / ".build/artifacts/sparkle/Sparkle/bin"


def tool(name, *args):
    done = subprocess.run([SPARKLE / name, "--account", ACCOUNT, "-p", *args], capture_output=True, text=True)
    if done.returncode:
        sys.exit(f"update-feed: {name}: {(done.stderr or done.stdout).strip()}")
    return base64.b64decode(done.stdout.strip(), validate=True)


def sign(data):
    # A name with no known extension: sign_update writes a warning into .md and .xml files.
    with tempfile.NamedTemporaryFile(suffix=".bin") as file:
        file.write(data)
        file.flush()
        return tool("sign_update", file.name).hex()


def plain(notes):
    """What's new, without the sections on downloading and installing, as the text the update window shows."""
    notes = notes.split("\n## ")[0].strip()
    notes = re.sub(r"\[([^\]]+)\]\([^)]+\)", r"\1", notes)
    return re.sub(r"(?m)^- ", "• ", notes.replace("**", "").replace("`", ""))


def main():
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    setup, notes, out = map(pathlib.Path, sys.argv[1:])
    named = re.fullmatch(r"Pulse-Windows-(\d+\.\d+\.\d+)-Setup\.exe", setup.name)
    if not named:
        sys.exit(f"update-feed: {setup.name} isn't named Pulse-Windows-X.Y.Z-Setup.exe")
    code = (ROOT / "windows/core/src/updates.rs").read_text()
    key = re.search(r"public_key: \[([^\]]+)\]", code.split("pub const CONFIG", 1)[1])[1]
    if bytes(int(byte, 16) for byte in re.findall(r"0x(\w\w)", key)) != tool("generate_keys"):
        sys.exit(f"update-feed: the key in core/src/updates.rs is not the Keychain's {ACCOUNT}")
    version, data = named[1], setup.read_bytes()
    signed = json.dumps({
        "version": version,
        "url": f"https://github.com/tommyent/pulse/releases/download/windows-v{version}/{setup.name}",
        "size": len(data),
        "notes": plain(notes.read_text()),
        "signature": sign(data),
    }, ensure_ascii=False)
    out.write_text(json.dumps({"signed": signed, "signature": sign(signed.encode())}, indent=2) + "\n")
    print(f"{out}: Pulse for Windows {version}, {len(data)} bytes")


main()
