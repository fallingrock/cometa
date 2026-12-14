"""Exercise the local install gate with temporary plist files only."""

import plistlib
import subprocess
import sys
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

if __package__:
    from .check_install import check_install
else:
    from check_install import check_install


class MacInstallTests(unittest.TestCase):
    def setUp(self):
        root = TemporaryDirectory()
        self.addCleanup(root.cleanup)
        self.target = Path(root.name) / "Local Applications" / "Cometa.app"
        self.info = self.target / "Contents" / "Info.plist"

    def installed(self, version, fmt=plistlib.FMT_XML, **overrides):
        self.info.parent.mkdir(parents=True, exist_ok=True)
        metadata = {
            "CFBundleIdentifier": "io.github.josete734.cometa",
            "CFBundleShortVersionString": version,
            "CFBundleVersion": version,
            **overrides,
        }
        self.info.write_bytes(plistlib.dumps(metadata, fmt=fmt))

    def test_new_install_reinstall_upgrade_and_explicit_rollback(self):
        versions = ("1.0.4", "1.1.0-alpha.4", "1.1.0-alpha.10", "1.1.0-beta.1",
                    "1.1.0-rc.2", "1.1.0-rc.10", "1.1.0", "1.1.1-alpha.1", "1.10.0")
        check_install(self.target, versions[0])
        self.assertFalse(self.target.exists())
        for i, current in enumerate(versions):
            self.installed(current, fmt=plistlib.FMT_BINARY)
            for j, requested in enumerate(versions):
                with self.subTest(current=current, requested=requested):
                    if j < i:
                        with self.assertRaisesRegex(ValueError, "--allow-downgrade"):
                            check_install(self.target, requested)
                        check_install(self.target, requested, allow_downgrade=True)
                    else:
                        check_install(self.target, requested)
        self.installed("v1.1.0-alpha.4")
        check_install(self.target, "v1.1.0")
        with self.assertRaises(ValueError):
            check_install(self.target, "v1.0.4")

    def test_unknown_versions_cannot_bypass_the_gate(self):
        for bad in ("", "1.0", "1.0.4-rc", "1.0.4-alpha.01", "1.1.0-nightly.1",
                    "1.0.4+local", "01.0.4", "18446744073709551616.0.0", 42):
            with self.subTest(version=bad):
                self.installed(bad)
                with self.assertRaises(ValueError):
                    check_install(self.target, "1.1.0", allow_downgrade=True)
                self.installed("1.0.4")
                with self.assertRaises(ValueError):
                    check_install(self.target, bad, allow_downgrade=True)

    def test_override_never_replaces_unidentified_or_inconsistent_bundles(self):
        for change in ({"CFBundleIdentifier": "other.app"}, {"CFBundleVersion": "1.1.0"}):
            self.installed("1.0.4", **change)
            with self.assertRaises(ValueError):
                check_install(self.target, "1.1.0", allow_downgrade=True)
        self.info.write_bytes(plistlib.dumps({"CFBundleIdentifier": "io.github.josete734.cometa"}))
        with self.assertRaises(ValueError):
            check_install(self.target, "1.1.0", allow_downgrade=True)
        self.info.unlink()
        with self.assertRaises(ValueError):
            check_install(self.target, "1.1.0", allow_downgrade=True)

    @unittest.skipIf(sys.platform == "win32", "Creating links on Windows may require privileges")
    def test_linked_bundle_or_metadata_is_never_replaced(self):
        self.installed("1.1.0")
        link = self.target.with_name("Linked.app")
        link.symlink_to(self.target, target_is_directory=True)
        with self.assertRaises(ValueError):
            check_install(link, "1.0.4", allow_downgrade=True)
        source = self.info.rename(self.info.with_name("real.plist"))
        self.info.symlink_to(source)
        with self.assertRaises(ValueError):
            check_install(self.target, "1.0.4", allow_downgrade=True)

    def test_cli_rechecks_destination_and_requires_the_exact_flag(self):
        command = [sys.executable, "-B", Path(__file__).with_name("check_install.py"),
                   self.target, "1.1.0-alpha.4"]
        self.installed("1.0.4")
        subprocess.run(command, check=True)
        self.installed("1.1.0")
        original = self.info.read_bytes()
        for args in ([], ["--allow"], ["--help"]):
            self.assertNotEqual(subprocess.run(command + args, capture_output=True).returncode, 0)
        subprocess.run(command + ["--allow-downgrade"], check=True)
        self.assertEqual(self.info.read_bytes(), original)
        self.info.write_bytes(b"broken")
        invalid = subprocess.run(command + ["--allow-downgrade"], capture_output=True)
        self.assertNotEqual(invalid.returncode, 0)


if __name__ == "__main__":
    unittest.main()
