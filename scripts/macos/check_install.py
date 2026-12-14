"""Check a local Cometa replacement without launching the installed app."""

import argparse
import plistlib
import re
import sys
from pathlib import Path
from xml.parsers.expat import ExpatError


NUMBER = r"(0|[1-9][0-9]{0,19})"
VERSION = re.compile(rf"v?{NUMBER}\.{NUMBER}\.{NUMBER}(?:-(alpha|beta|rc)\.{NUMBER})?")


def version_key(value):
    match = VERSION.fullmatch(value) if isinstance(value, str) else None
    if not match:
        raise ValueError("Unrecognized Cometa version.")
    major, minor, patch, channel, build = match.groups()
    numbers = tuple(map(int, (major, minor, patch, build or "0")))
    if max(numbers) >= 2**64:
        raise ValueError("Unrecognized Cometa version.")
    return (*numbers[:3], ("alpha", "beta", "rc", None).index(channel), numbers[3])


def check_install(target, requested, *, allow_downgrade=False):
    desired = version_key(requested)
    try:
        target.lstat()
    except FileNotFoundError:
        return
    contents = target / "Contents"
    info = contents / "Info.plist"
    if any(p.is_symlink() for p in (target, contents, info)) or not info.is_file():
        raise ValueError("Expected an existing Cometa bundle without symbolic links.")
    with info.open("rb") as stream:
        metadata = plistlib.load(stream)
    if not isinstance(metadata, dict) or metadata.get("CFBundleIdentifier") != "io.github.josete734.cometa":
        raise ValueError("Existing app is not a Cometa install.")
    installed = metadata.get("CFBundleShortVersionString")
    if installed != metadata.get("CFBundleVersion"):
        raise ValueError("Inconsistent Cometa versions in Info.plist.")
    if version_key(installed) > desired and not allow_downgrade:
        raise ValueError(
            f"Cometa {installed} is newer than {requested}. "
            "For an intentional rollback, run bash scripts/install-macos.sh --allow-downgrade."
        )


if __name__ == "__main__":
    # This is an installer gate. Even --help must never exit successfully here.
    parser = argparse.ArgumentParser(allow_abbrev=False, add_help=False)
    parser.add_argument("target", type=Path)
    parser.add_argument("version")
    parser.add_argument("--allow-downgrade", action="store_true")
    args = parser.parse_args()
    try:
        check_install(args.target, args.version, allow_downgrade=args.allow_downgrade)
    except (OSError, ValueError, plistlib.InvalidFileException, ExpatError) as error:
        print(f"Installation stopped. {error} Existing app left unchanged.", file=sys.stderr)
        sys.exit(1)
