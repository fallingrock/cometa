"""Offline tests for unsigned Windows packages and the stable release gate."""

import importlib.util
import sys
import unittest
from hashlib import sha256
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch
from zipfile import ZipFile

if __package__:
    from . import verify_release as release
else:
    import verify_release as release


def load_packager():
    path = Path(__file__).with_name("windows-portable.py")
    spec = importlib.util.spec_from_file_location("windows_portable", path)
    module = importlib.util.module_from_spec(spec)
    with patch.dict(sys.modules, {"verify_release": release}):
        spec.loader.exec_module(module)
    return module


class ReleaseTests(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        workspace = patch.object(release, "ROOT", self.root)
        workspace.start()
        self.addCleanup(workspace.stop)
        self.dist = self.root / "dist"
        self.dist.mkdir()

    def workspace(self, version):
        # A dependency may also have a stable-looking version.
        (self.root / "Cargo.toml").write_text(
            f'[workspace.package]\nversion = "{version}"\n'
            '[workspace.dependencies.foo]\nversion = "9.9.9"\n',
            encoding="utf-8",
        )

    def package(self, version):
        self.workspace(version)
        (self.dist / release.EXE).write_bytes(b"MZ test fixture")
        for name in ("LICENSE", "THIRD-PARTY.md"):
            (self.root / name).write_bytes(b"fixture")
        (self.root / "CHANGELOG.md").write_text(f"## [{version}]\n\nTest\n", encoding="utf-8")
        ffmpeg = self.root / "ffmpeg"
        (ffmpeg / "bin").mkdir(parents=True, exist_ok=True)
        for name in release.MEMBERS:
            if name.endswith(".dll") and not name.startswith("onnx"):
                (ffmpeg / "bin" / name).write_bytes(b"fixture")
        (ffmpeg / "LICENSE.txt").write_bytes(b"fixture")
        portable = load_packager()
        wheel = self.root / "test.whl"
        with ZipFile(wheel, "w") as archive:
            for name in portable.ORT:
                archive.writestr(name, b"fixture")
        # Only the synthetic wheel is trusted in this process. No network or signing.
        portable.WHEEL_SHA = sha256(wheel.read_bytes()).hexdigest()
        portable.package(self.dist, ffmpeg, wheel)

    def test_exact_package_and_digests_cover_the_full_preview_or_stable_version(self):
        for v in ("1.1.0-alpha.1", "1.1.0-alpha.2", "1.1.0-beta.1", "1.1.0-rc.3", "1.1.0"):
            with self.subTest(version=v):
                self.package(v)
                for name in (release.EXE, release.ZIP):
                    digest = sha256((self.dist / name).read_bytes()).hexdigest()
                    self.assertEqual(
                        (self.dist / (name + ".sha256")).read_bytes(),
                        f"{digest}  {name}\n# cometa v{v}\n".encode("ascii"),
                    )

    def test_updater_accepts_exact_exe_limit_and_rejects_one_byte_over(self):
        self.package("1.1.0")
        # Use the real package and hashes, shrinking the limit to the fixture.
        # The portable ZIP is larger and never goes through the EXE updater.
        size = (self.dist / release.EXE).stat().st_size
        self.assertGreater((self.dist / release.ZIP).stat().st_size, size)
        with patch.object(release, "MAX_EXE_BYTES", size):
            release.verify_package(self.dist)
        with patch.object(release, "MAX_EXE_BYTES", size - 1):
            with self.assertRaisesRegex(ValueError, "exceeds the updater limit"):
                release.verify_package(self.dist)
            for name in (release.EXE, release.ZIP):
                (self.dist / (name + ".sha256.sig")).write_bytes(bytes(64))
            with patch.object(release, "TemporaryDirectory", side_effect=AssertionError):
                with self.assertRaisesRegex(ValueError, "exceeds the updater limit"):
                    release.verify_signed(self.dist)
        self.assertEqual(release.MAX_EXE_BYTES, 150 * 1024 * 1024)

    def test_size_checks_cover_the_zipped_exe_and_checksum_files(self):
        self.package("1.1.0-alpha.4")
        archive = self.dist / release.ZIP
        with ZipFile(archive) as source:
            members = {name: source.read(name) for name in source.namelist()}
        size = len(members[release.EXE])
        members[release.EXE] += b"!"
        with ZipFile(archive, "w") as target:
            for name, payload in members.items():
                target.writestr(name, payload)
        (self.dist / (release.ZIP + ".sha256")).write_bytes(release.checksum(archive))
        with patch.object(release, "MAX_EXE_BYTES", size):
            with self.assertRaisesRegex(ValueError, "exceeds the updater limit"):
                release.verify_package(self.dist)
        self.package("1.1.0")
        (self.dist / (release.EXE + ".sha256")).write_bytes(bytes(1025))
        with self.assertRaisesRegex(ValueError, "checksum size limit"):
            release.verify_package(self.dist)

    def test_unsigned_preview_never_passes_the_stable_tag_or_signature_gate(self):
        self.workspace("1.1.0-alpha.2")
        for tag in ("v1.1.0-alpha.2", "v1.1.0", "v9.9.9"):
            with self.assertRaisesRegex(ValueError, "stable"):
                release.check_tag(tag)
        with self.assertRaisesRegex(ValueError, "stable"):
            release.verify_signed(self.dist)
        self.workspace("1.1.0")
        release.check_tag("v1.1.0")
        for tag in ("1.1.0", "v1.1.0-rc.1", "v1.0.4", "v9.9.9", "v1.1.00"):
            with self.assertRaises(ValueError):
                release.check_tag(tag)

    def test_changing_only_the_workspace_or_checksums_does_not_relabel_a_package(self):
        self.package("1.1.0-alpha.1")
        self.workspace("1.1.0-alpha.2")
        with self.assertRaisesRegex(ValueError, "checksum"):
            release.verify_package(self.dist)
        for name in (release.EXE, release.ZIP):
            (self.dist / (name + ".sha256")).write_bytes(release.checksum(self.dist / name))
        with self.assertRaisesRegex(ValueError, "release notes"):
            release.verify_package(self.dist)

    def test_malformed_version_cannot_fall_back_to_a_dependency_version(self):
        for v in ("1.1", "1.01.0", "1.1.0-nightly.1", "1.1.0-beta", "1.1.0-rc.01",
                  "1.1.0-alpha.-1", "1.1.0-rc.1.2", "1.1.0-rc.18446744073709551616"):
            with self.subTest(version=v), self.assertRaises(ValueError):
                self.workspace(v)
                release.version()


if __name__ == "__main__":
    unittest.main()
