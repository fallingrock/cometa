"""Offline tests for unsigned Windows packages and the stable release gate."""

import importlib.util
import json
import subprocess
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
        # Preserve these upgrade scenarios when the public baseline advances.
        baseline = patch.object(release, "BASE_VERSION", "1.0.4")
        baseline.start()
        self.addCleanup(baseline.stop)
        self.dist = self.root / "dist"
        self.dist.mkdir()

    def workspace(self, version):
        # A dependency may also have a stable-looking version.
        (self.root / "Cargo.toml").write_text(
            f'[workspace.package]\nversion = "{version}"\n'
            '[workspace.dependencies.foo]\nversion = "9.9.9"\n',
            encoding="utf-8",
        )

    def package(self, version, notes=None):
        self.workspace(version)
        (self.dist / release.EXE).write_bytes(b"MZ test fixture")
        for name in ("LICENSE", "THIRD-PARTY.md"):
            (self.root / name).write_bytes(b"fixture")
        if notes is None:
            stamp = "Unreleased" if "-" in version else "2026-12-14"
            notes = f"## [{version}] — {stamp}\n\nTest\n"
        (self.root / "CHANGELOG.md").write_text(
            "# Changelog\n\n" + notes, encoding="utf-8"
        )
        ffmpeg = self.root / "ffmpeg"
        (ffmpeg / "bin").mkdir(parents=True, exist_ok=True)
        for name, source in release.ui_licenses().items():
            source.parent.mkdir(parents=True, exist_ok=True)
            source.write_text(name, encoding="utf-8")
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
        for v in (
            "1.1.0-alpha.1",
            "1.1.0-alpha.2",
            "1.1.0-beta.1",
            "1.1.0-rc.3",
            "1.1.0",
        ):
            with self.subTest(version=v):
                self.package(v)
                for name in (release.EXE, release.ZIP):
                    digest = sha256((self.dist / name).read_bytes()).hexdigest()
                    self.assertEqual(
                        (self.dist / (name + ".sha256")).read_bytes(),
                        f"{digest}  {name}\n# cometa v{v}\n".encode("ascii"),
                    )

    def installer(self, version="1.1.1"):
        self.package(version)
        portable = load_packager()
        compiler = self.root / "Inno Setup 7" / "ISCC.exe"

        def compile_fixture(command, *, check, timeout):
            self.assertEqual(command[0], compiler)
            self.assertTrue(check)
            self.assertIn("/DCometaVersion=" + version, command)
            self.assertIn("/DFileVersion=" + version.split("-")[0] + ".0", command)
            payload = Path(
                next(
                    arg.split("=", 1)[1]
                    for arg in command[1:-1]
                    if arg.startswith("/DPayloadDir=")
                )
            )
            output = Path(
                next(arg[2:] for arg in command[1:-1] if arg.startswith("/O"))
            )
            self.assertEqual(
                {
                    p.relative_to(payload).as_posix()
                    for p in payload.rglob("*")
                    if p.is_file()
                },
                release.MEMBERS.union(release.ui_licenses()),
            )
            portable.compare_payload(self.dist / release.ZIP, payload)
            # Synthetic DOS + PE/COFF headers only. Never run this fixture.
            header = b"MZ".ljust(60, b"\0") + (64).to_bytes(4, "little")
            (output / release.SETUP).write_bytes(header + b"PE\0\0\x64\x86")

        with patch.object(subprocess, "run", side_effect=compile_fixture):
            portable.build_installer(self.dist, compiler)
        return self.dist / release.SETUP

    def test_setup_is_required_by_version_and_checked_before_signing(self):
        self.package("1.1.1")
        with self.assertRaisesRegex(ValueError, "Cometa-Setup"):
            release.verify_package(self.dist)
        for v in ("1.1.1", "1.1.2-beta.2"):
            setup = self.installer(v)
            digest = sha256(setup.read_bytes()).hexdigest()
            check = self.dist / (release.SETUP + ".sha256")
            self.assertEqual(
                check.read_bytes(),
                f"{digest}  {release.SETUP}\n# cometa v{v}\n".encode("ascii"),
            )
            setup.write_bytes(setup.read_bytes()[:-2] + b"\x4c\x01")
            with self.assertRaisesRegex(ValueError, "checksum"):
                release.verify_package(self.dist)
            check.write_bytes(release.checksum(setup))
            with self.assertRaisesRegex(ValueError, "x64"):
                release.verify_package(self.dist)

    def test_signed_asset_set_changes_at_1_1_1_and_all_signatures_are_checked(self):
        for v in ("1.0.4", "1.1.0", "1.1.1"):
            with self.subTest(version=v):
                names = [release.EXE, release.ZIP]
                if v == "1.1.1":
                    self.installer(v)
                    names.append(release.SETUP)
                else:
                    self.package(v)
                for name in names:
                    (self.dist / (name + ".sha256.sig")).write_bytes(bytes(64))
                # Check that every exact digest/signature pair reaches OpenSSL.
                with patch.object(subprocess, "run") as verify:
                    release.verify_signed(self.dist)
                    self.assertEqual(verify.call_count, len(names))
                    for call, name in zip(verify.call_args_list, names):
                        self.assertTrue(call.kwargs["check"])
                        self.assertIn("-verify", call.args[0])
                        self.assertEqual(
                            call.args[0][-4:],
                            [
                                "-in",
                                self.dist / (name + ".sha256"),
                                "-sigfile",
                                self.dist / (name + ".sha256.sig"),
                            ],
                        )
        with patch.object(
            subprocess,
            "run",
            side_effect=[None, None, subprocess.CalledProcessError(1, "openssl")],
        ):
            with self.assertRaises(subprocess.CalledProcessError):
                release.verify_signed(self.dist)
        (self.dist / (release.SETUP + ".sha256.sig")).unlink()
        with self.assertRaisesRegex(ValueError, "3 assets"):
            release.verify_signed(self.dist)

    def test_installed_payload_must_match_every_library_and_document(self):
        self.package("1.1.1")
        portable = load_packager()
        folder = self.root / "Test install"
        archive = self.dist / release.ZIP
        with ZipFile(archive) as z:
            z.extractall(folder)
        portable.compare_payload(archive, folder)
        for member in release.MEMBERS:
            path = folder / member
            data = path.read_bytes()
            path.write_bytes(data + b"!")
            with self.assertRaisesRegex(RuntimeError, "differs"):
                portable.compare_payload(archive, folder)
            path.write_bytes(data)
        (folder / "onnxruntime.dll").unlink()
        with self.assertRaisesRegex(RuntimeError, "onnxruntime.dll"):
            portable.compare_payload(archive, folder)

    def test_native_test_refuses_local_machines(self):
        portable = load_packager()
        with patch.dict(
            portable.os.environ, {"COMETA_RUNNER_ENVIRONMENT": "self-hosted"}
        ):
            with self.assertRaisesRegex(RuntimeError, "disposable"):
                portable.test_installer(self.dist, Path("ISCC.exe"))

    def test_upgrade_from_grafito_preserves_the_installed_runtime_and_rolls_back(self):
        with patch.object(release, "BASE_VERSION", "1.2.0"):
            portable = load_packager()
            previous = self.previous_package(portable)
            self.installer("1.3.0")
            release.verify_package(self.dist)
            with patch.object(portable, "exercise") as launch:
                portable.check_upgrade(previous, self.dist, self.root)
                self.assertEqual(
                    [call.args[2] for call in launch.call_args_list],
                    ["1.2.0", "1.3.0", "1.2.0"],
                )

    def test_grafito_includes_matching_notices_and_upgrades_from_1_1_1(self):
        with patch.object(release, "BASE_VERSION", "1.1.1"):
            portable = load_packager()
            previous = self.previous_package(portable)
            self.installer("1.2.0")
            release.verify_package(self.dist)
            with ZipFile(self.dist / release.ZIP) as z:
                for name in ("OFL.txt", "OFL-BigShoulders.txt", "OFL-Inter.txt", "Lucide.txt",
                             "interface-licenses.md"):
                    self.assertIn("licenses/" + name, z.namelist())
            with patch.object(portable, "exercise") as launch:
                portable.check_upgrade(previous, self.dist, self.root)
                self.assertEqual(
                    [call.args[2] for call in launch.call_args_list],
                    ["1.1.1", "1.2.0", "1.1.1"],
                )
            release.ui_licenses()["licenses/OFL-Inter.txt"].write_bytes(b"mismatch")
            with self.assertRaisesRegex(ValueError, "OFL-Inter"):
                release.verify_portable(self.dist)

    def test_updated_baseline_rehearses_1_1_0_to_1_1_1_and_rollback(self):
        with patch.object(release, "BASE_VERSION", "1.1.0"):
            portable = load_packager()
            previous = self.previous_package(portable)
            self.installer()
            with patch.object(portable, "exercise") as launch:
                portable.check_upgrade(previous, self.dist, self.root)
                self.assertEqual(
                    [call.args[2] for call in launch.call_args_list],
                    ["1.1.0", "1.1.1", "1.1.0"],
                )
            self.assertEqual(
                (self.root / "Previous install" / release.EXE).read_bytes(),
                b"MZ original",
            )

    def previous_package(self, portable):
        previous = self.root / "previous.zip"
        with ZipFile(previous, "w") as archive:
            archive.writestr(release.EXE, b"MZ original")
            archive.writestr("avcodec-63.dll", b"previous FFmpeg")
        portable.BASE_SHA256 = sha256(previous.read_bytes()).hexdigest()
        return previous

    def test_upgrade_uses_installed_dlls_and_restores_the_original_even_on_error(self):
        portable = load_packager()
        previous = self.previous_package(portable)
        cases = [
            ("1.1.0-alpha.7", fail)
            for fail in (None, "launch", "settings.json", "language")
        ]
        cases.extend([("1.1.0-alpha.21", None), ("1.1.0", None)])
        for candidate, fail in cases:
            with (
                self.subTest(candidate=candidate, fail=fail),
                TemporaryDirectory() as work,
            ):
                self.package(candidate)
                seen = []

                def exercise(install, root, expected, *, check_profile=False):
                    seen.append(expected)
                    self.assertEqual(root, Path(work))
                    self.assertEqual(check_profile, len(seen) == 2)
                    self.assertEqual(
                        (install / "avcodec-63.dll").read_bytes(), b"previous FFmpeg"
                    )
                    binary = b"MZ test fixture" if len(seen) == 2 else b"MZ original"
                    self.assertEqual((install / release.EXE).read_bytes(), binary)
                    home = root / "home"
                    self.assertEqual(
                        json.loads((home / "settings.json").read_bytes()),
                        {"fast_render": True, "check_updates": False},
                    )
                    self.assertEqual((home / "language").read_bytes(), b"ca")
                    if check_profile and fail == "launch":
                        raise RuntimeError("Simulated launch failure")
                    if check_profile and fail:
                        (home / fail).write_bytes(b"changed")

                with patch.object(portable, "exercise", side_effect=exercise):
                    if fail:
                        error = (
                            "Simulated launch"
                            if fail == "launch"
                            else "modified the test profile"
                        )
                        with self.assertRaisesRegex(RuntimeError, error):
                            portable.check_upgrade(previous, self.dist, Path(work))
                    else:
                        portable.check_upgrade(previous, self.dist, Path(work))
                expected = [portable.BASE_VERSION, candidate]
                if not fail:
                    expected.append(portable.BASE_VERSION)
                self.assertEqual(seen, expected)
                exe = Path(work) / "Previous install" / release.EXE
                self.assertEqual(exe.read_bytes(), b"MZ original")

    def test_model_marker_must_survive_every_upgrade_stage(self):
        portable = load_packager()
        previous = self.previous_package(portable)
        self.package("1.1.0")
        for stage, message in [
            (1, "previous version"),
            (2, "upgrade modified"),
            (3, "Rollback"),
        ]:
            for delete in (False, True):
                with (
                    self.subTest(stage=stage, delete=delete),
                    TemporaryDirectory() as work,
                ):
                    seen = []

                    def exercise(install, root, expected, *, check_profile=False):
                        seen.append(expected)
                        marker = install / "models" / "preserve-test.bin"
                        self.assertEqual(
                            marker.read_bytes(), b"\x00Cometa model marker\xff"
                        )
                        if len(seen) == stage:
                            if delete:
                                marker.unlink()
                            else:
                                marker.write_bytes(b"corrupt")

                    with patch.object(portable, "exercise", side_effect=exercise):
                        with self.assertRaisesRegex(RuntimeError, message):
                            portable.check_upgrade(previous, self.dist, Path(work))
                    self.assertEqual(len(seen), stage)
                    exe = Path(work) / "Previous install" / release.EXE
                    self.assertEqual(exe.read_bytes(), b"MZ original")

    def test_equal_or_older_candidate_never_reaches_extraction_or_launch(self):
        portable = load_packager()
        previous = self.previous_package(portable)
        with patch.object(portable, "exercise", side_effect=AssertionError):
            for candidate in ("1.0.3", "1.0.4-alpha.21", "1.0.4-rc.1", "1.0.4"):
                with self.subTest(candidate=candidate), TemporaryDirectory() as work:
                    self.package(candidate)
                    with self.assertRaisesRegex(ValueError, "newer than"):
                        portable.check_upgrade(previous, self.dist, Path(work))
                    self.assertFalse((Path(work) / "Previous install").exists())

    def test_upgrade_compares_numbers_and_requires_a_stable_baseline(self):
        for suffix in ("", "-alpha.21", "-beta.1", "-rc.2"):
            release.check_upgrade_version("1.0.10" + suffix, "1.0.9", rehearsal=True)
            with self.assertRaisesRegex(ValueError, "newer than"):
                release.check_upgrade_version(
                    "1.0.9" + suffix, "1.0.10", rehearsal=True
                )
        for baseline in ("1.0.4-alpha.1", "1.00.4", "1.0.18446744073709551616"):
            with self.assertRaisesRegex(ValueError, "stable"):
                release.check_upgrade_version("1.1.0", baseline, rehearsal=True)

    def test_publication_requires_a_newer_stable_but_archives_remain_verifiable(self):
        (self.root / "docs").mkdir()
        for candidate in ("1.0.3", "1.0.4", "1.0.10", "1.1.0-alpha.21", "1.1.0"):
            with self.subTest(candidate=candidate):
                self.package(candidate)
                tag = "v" + candidate
                (self.root / "docs/macos.md").write_text(
                    self.mac_guide(candidate), encoding="utf-8"
                )
                if "-" in candidate:
                    with self.assertRaisesRegex(ValueError, "stable"):
                        release.main(["--check-tag", tag])
                elif candidate in ("1.0.3", "1.0.4"):
                    release.main(["--check-historical-tag", tag])
                    release.verify_package(self.dist)
                    with self.assertRaisesRegex(ValueError, "newer than"):
                        release.main(["--check-tag", tag])
                else:
                    release.main(["--check-tag", tag])

    def test_candidate_must_confirm_profile_loading_before_selftest(self):
        self.workspace("1.1.0")
        portable = load_packager()
        for code, output in [
            (0, b"OK UPGRADE PROFILE\r\n"),
            (0, b""),
            (1, b"OK UPGRADE PROFILE"),
        ]:
            with self.subTest(code=code, output=output):
                probe = subprocess.CompletedProcess([], code, stdout=output)
                selftest = subprocess.CompletedProcess(
                    [], 0, stdout=b"ONNX Runtime: OK\nOK LOCAL"
                )
                with (
                    patch.dict(
                        portable.os.environ, SystemRoot="Windows", COMETA_LANG="es"
                    ),
                    patch.object(
                        subprocess, "check_output", return_value=b"Cometa 1.1.0 (test)"
                    ),
                    patch.object(
                        subprocess, "run", side_effect=[probe, selftest]
                    ) as run,
                    patch.object(portable, "open_window") as window,
                ):
                    if code or not output:
                        with self.assertRaisesRegex(
                            RuntimeError, "load the upgrade test profile"
                        ):
                            portable.exercise(
                                self.dist, self.root, "1.1.0", check_profile=True
                            )
                        self.assertEqual(run.call_count, 1)
                    else:
                        portable.exercise(
                            self.dist, self.root, "1.1.0", check_profile=True
                        )
                        self.assertEqual(
                            run.call_args_list[1].args[0][-1], "--selftest"
                        )
                        window.assert_called_once()
                    call = run.call_args_list[0]
                    self.assertEqual(
                        call.args[0],
                        [
                            self.dist / release.EXE,
                            "--check-upgrade-profile",
                            self.root / "home",
                        ],
                    )
                    self.assertNotIn("COMETA_LANG", call.kwargs["env"])

    def test_wrong_baseline_is_rejected_before_extraction_or_launch(self):
        self.package("1.1.0-alpha.7")
        portable = load_packager()
        previous = self.root / "previous.zip"
        previous.write_bytes(b"not the signed ZIP")
        with patch.object(portable, "exercise", side_effect=AssertionError):
            with self.assertRaisesRegex(ValueError, "official Cometa"):
                portable.check_upgrade(previous, self.dist, self.root)
        self.assertFalse((self.root / "Previous install").exists())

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
            with patch.object(
                release, "TemporaryDirectory", side_effect=AssertionError
            ):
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
        self.package("1.1.0")
        (self.root / "docs").mkdir()
        (self.root / "docs/macos.md").write_text(
            self.mac_guide("1.1.0"), encoding="utf-8"
        )
        release.check_tag("v1.1.0")
        for tag in ("1.1.0", "v1.1.0-rc.1", "v1.0.4", "v9.9.9", "v1.1.00"):
            with self.assertRaises(ValueError):
                release.check_tag(tag)

    @staticmethod
    def mac_guide(v):
        repo = "https://github.com/josete734/cometa"
        archive = f"{repo}/archive/refs/tags/v{v}.zip"
        return (
            f"  git clone --depth 1 --branch v{v} {repo}.git cometa-{v} &&\n"
            f"  cd cometa-{v} &&\n  bash scripts/install-macos.sh\n"
            f"[ZIP]({archive}) and [código]({archive})\n"
            "Historical note about v1.0.4.\n"
        )

    def test_mac_guide_rejects_stale_clone_folder_or_either_download(self):
        guide = self.mac_guide("1.1.0")
        release.check_mac_guide("v1.1.0", guide)
        for text in (
            "--branch v1.1.0",
            ".git cometa-1.1.0",
            "cd cometa-1.1.0",
            "[ZIP](https://github.com/josete734/cometa/archive/refs/tags/v1.1.0.zip)",
            "[código](https://github.com/josete734/cometa/archive/refs/tags/v1.1.0.zip)",
        ):
            with self.subTest(text=text), self.assertRaisesRegex(ValueError, "Mac"):
                release.check_mac_guide(
                    "v1.1.0", guide.replace(text, text.replace("1.1.0", "1.0.4"))
                )

    def test_final_release_branch_checks_its_own_version_and_real_install_guide(self):
        (self.root / "docs").mkdir()
        guide = self.root / "docs/macos.md"
        guide.write_text(self.mac_guide("1.0.4"), encoding="utf-8")
        branch = ["--check-branch", "release/1.1.0"]
        self.package("1.1.0-alpha.22")
        for name in ("main", "feature/1.1.0-review", "release/1.1.0-rc.1"):
            release.main(["--check-branch", name])
        with self.assertRaisesRegex(ValueError, "stable"):
            release.main(branch)
        self.package("1.1.0")
        with self.assertRaisesRegex(ValueError, "Mac"):
            release.main(branch)
        guide.write_text(self.mac_guide("1.1.0"), encoding="utf-8")
        release.main(branch)
        for name in ("release/1.1.1", "release/1.01.0"):
            with self.subTest(name=name), self.assertRaises(ValueError):
                release.main(["--check-branch", name])

    def test_package_must_match_checkout_even_with_valid_version_and_fresh_checksums(
        self,
    ):
        archive = self.dist / release.ZIP

        def repack(members):
            with ZipFile(archive, "w") as z:
                for name, payload in members.items():
                    z.writestr(name, payload)
            (self.dist / (release.ZIP + ".sha256")).write_bytes(
                release.checksum(archive)
            )

        for doc in ("CHANGELOG.md", "LICENSE", "THIRD-PARTY.md"):
            with self.subTest(doc=doc):
                self.package("1.1.0")
                with ZipFile(archive) as z:
                    members = {n: z.read(n) for n in z.namelist()}
                entry = "licenses/" + doc
                lf = members[entry].replace(b"\r\n", b"\n")
                for data in (lf, lf.replace(b"\n", b"\r\n")):
                    members[entry] = data
                    repack(members)
                    release.verify_package(self.dist)
                members[entry] += b"Different text\r\n"
                repack(members)
                with self.assertRaisesRegex(ValueError, doc):
                    release.verify_package(self.dist)

    def test_draft_notes_match_about_and_stop_at_any_second_level_heading(self):
        (self.root / "docs").mkdir()
        (self.root / "docs/macos.md").write_text(
            self.mac_guide("1.1.0"), encoding="utf-8"
        )
        notes = "### Video\n\nRevisión del vídeo.\n"
        self.package(
            "1.1.0",
            "## [1.1.0] — 2026-12-15\n\n"
            + notes
            + "\n## Archive\n\nOlder info\n\n## [1.0.4] — 2026-12-14\n\nEarlier.\n",
        )
        path = self.root / "notes.md"
        release.main(["--check-tag", "v1.1.0", "--notes-file", str(path)])
        self.assertEqual(path.read_bytes(), notes.encode("utf-8"))
        path.unlink()
        with self.assertRaises(ValueError):
            release.main(["--check-tag", "v1.1.1", "--notes-file", str(path)])
        self.assertFalse(path.exists())

    def test_changing_only_the_workspace_or_checksums_does_not_relabel_a_package(self):
        self.package("1.1.0-alpha.1")
        self.workspace("1.1.0-alpha.2")
        with self.assertRaisesRegex(ValueError, "checksum"):
            release.verify_package(self.dist)
        for name in (release.EXE, release.ZIP):
            (self.dist / (name + ".sha256")).write_bytes(
                release.checksum(self.dist / name)
            )
        with self.assertRaisesRegex(ValueError, "release notes"):
            release.verify_package(self.dist)

    def test_release_notes_support_local_previews_and_keep_prior_sections(self):
        old = "## [1.0.4] — 2026-12-14\n\n**Windows x64** · Extract the ZIP.\n"
        preview = "## [1.1.0-alpha.10] — Unreleased\n\n### Review\n\nNew feature.\n"
        stable = "## [1.1.0] — 2026-12-15\n\nRelease notes.\n"
        (self.root / "docs").mkdir()
        for v, notes in (
            ("1.0.4", old),
            ("1.1.0-alpha.10", preview + old),
            ("1.1.0", stable + preview + old),
        ):
            with self.subTest(version=v):
                self.package(v, notes)
                if "-" not in v:
                    (self.root / "docs/macos.md").write_text(
                        self.mac_guide(v), encoding="utf-8"
                    )
                    release.check_tag("v" + v)

    def test_tag_and_zip_reject_conflicting_or_unfinished_release_notes(self):
        (self.root / "docs").mkdir()
        (self.root / "docs/macos.md").write_text(
            self.mac_guide("1.1.0"), encoding="utf-8"
        )
        stable = "## [1.1.0] — 2026-12-15\n\nFinal.\n"
        preview = "## [1.1.0-alpha.10] — Unreleased\n\nPreview.\n"
        for notes in (
            "",
            preview + stable,
            stable + preview + stable,
            stable.replace("Final.", "   ") + preview,
            stable.replace("2026-12-15", "Unreleased"),
            stable.replace("2026-12-15", "2026-02-31"),
            stable.replace(" — 2026-12-15", ""),
        ):
            with self.subTest(notes=notes):
                with self.assertRaisesRegex(ValueError, "release notes"):
                    self.package("1.1.0", notes)
                with self.assertRaisesRegex(ValueError, "release notes"):
                    release.check_tag("v1.1.0")
        with self.assertRaisesRegex(ValueError, "release notes"):
            self.package(
                "1.1.0-alpha.1", preview + preview.replace("alpha.10", "alpha.1")
            )

    def test_malformed_version_cannot_fall_back_to_a_dependency_version(self):
        for v in (
            "1.1",
            "1.01.0",
            "1.1.0-nightly.1",
            "1.1.0-beta",
            "1.1.0-rc.01",
            "1.1.0-alpha.-1",
            "1.1.0-rc.1.2",
            "1.1.0-rc.18446744073709551616",
        ):
            with self.subTest(version=v), self.assertRaises(ValueError):
                self.workspace(v)
                release.version()


class MacRecipeTests(unittest.TestCase):
    def test_release_and_upgrade_rehearsal_share_the_min_macos_14_recipe(self):
        root = Path(__file__).resolve().parents[1]
        dist = (root / "scripts/macos/distribute.sh").read_text(encoding="utf-8")
        build = (root / "scripts/macos/build-video.sh").read_text(encoding="utf-8")
        rehearsal = (root / "scripts/macos/rehearse_upgrade.py").read_text(
            encoding="utf-8"
        )
        self.assertIn('bash scripts/macos/build-video.sh "$work"', dist)
        self.assertNotIn("ffmpeg-9.1", dist)
        self.assertIn("MACOSX_DEPLOYMENT_TARGET=14.0", build)
        self.assertIn("--extra-cflags=-mmacosx-version-min=14.0", build)
        self.assertIn("--extra-ldflags='-mmacosx-version-min=14.0", build)
        self.assertIn(
            "1a4d394ae63d190a526cd052eb4415c156b5c5e2df37efab41a7de0b8fde2433", build
        )
        self.assertIn("avfoundation-9.1.patch", build)
        self.assertIn("patch -p1", build)
        self.assertTrue((root / "scripts/macos/avfoundation-9.1.patch").is_file())
        self.assertIn('"scripts/macos/build-video.sh"', rehearsal)
        self.assertIn('LSMinimumSystemVersion"] == "14.0"', rehearsal)


class PinTests(unittest.TestCase):
    """Toolchain and FFmpeg pins live in one place and the workflows read it."""

    repo = Path(__file__).resolve().parent.parent

    def test_rust_toolchain_is_pinned_once_and_workflows_do_not_float(self):
        toolchain = (self.repo / "rust-toolchain.toml").read_text(encoding="utf-8")
        self.assertRegex(toolchain, r'channel = "\d+\.\d+\.\d+"')
        for name in ("ci", "build-artifact", "macos"):
            text = (self.repo / ".github" / "workflows" / f"{name}.yml").read_text(encoding="utf-8")
            self.assertNotIn("toolchain: stable", text, name)

    def test_ci_matrix_covers_every_screen_size(self):
        import re

        script = (self.repo / "ui" / "scripts" / "screens.mjs").read_text(encoding="utf-8")
        workflow = (self.repo / ".github" / "workflows" / "ci.yml").read_text(encoding="utf-8")
        sizes = re.findall(r"\d+x\d+", re.search(r"const SIZES = \[(.*?)\]", script).group(1))
        matrix = re.search(r"size: \[(.*?)\]", workflow).group(1).split(", ")
        self.assertEqual(matrix, sizes)

    def test_windows_ffmpeg_pin_is_the_same_everywhere_and_not_a_daily_build(self):
        import re

        pins = set()
        for name in ("ci", "build-artifact"):
            text = (self.repo / ".github" / "workflows" / f"{name}.yml").read_text(encoding="utf-8")
            pins.add(tuple(re.findall(r"FFMPEG_(?:ZIP|SHA256): (\S+)", text)))
        self.assertEqual(len(pins), 1, pins)
        url, digest = pins.pop()
        self.assertRegex(digest, r"^[0-9a-f]{64}$")
        # BtbN prunes daily builds after 14 days; the 30th/31st build is kept.
        self.assertRegex(url, r"/autobuild-\d{4}-\d{2}-(30|31)-")
        for doc in ("docs/instalar.md", "docs/en/install.md"):
            self.assertIn(url, (self.repo / doc).read_text(encoding="utf-8"), doc)


if __name__ == "__main__":
    unittest.main()
