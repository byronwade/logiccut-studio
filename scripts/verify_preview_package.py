"""Offline tests for manifest and ZIP publication. No installed build is used."""

from pathlib import Path
import hashlib
import re
import tempfile
import threading
from unittest import TestCase, main, mock
import zipfile
import assemble_preview as build


class Publishing(TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.folder = self.root / "app"
        self.folder.mkdir()
        self.file = self.folder / "sample.exe"
        self.file.write_bytes(b"synthetic")
        self.out = self.root / "output"
        self.out.mkdir()

    def test_manifest_only_appears_after_hashing_finishes(self):
        hashing = threading.Event()
        resume = threading.Event()
        errors = []
        original = build.sha

        def pause(file):
            hashing.set()
            if not resume.wait(timeout=20):
                raise TimeoutError("The other reader never arrived.")
            return original(file)

        def produce():
            try:
                build.write_manifest(self.folder)
            except BaseException as e:
                errors.append(e)

        with mock.patch.object(build, "sha", side_effect=pause):
            thread = threading.Thread(target=produce)
            thread.start()
            try:
                self.assertTrue(hashing.wait(timeout=20))
                self.assertEqual(list(self.folder.iterdir()), [self.file])
                with self.assertRaisesRegex(ValueError, "Assembly is incomplete"):
                    build.archive(self.folder, self.out)
                self.assertFalse(list(self.out.iterdir()))
            finally:
                resume.set()
                thread.join(20)
            self.assertFalse(thread.is_alive())
            self.assertEqual(errors, [])
        self.assertEqual(
            build.manifest(self.folder), {self.file.name: original(self.file)}
        )
        with self.assertRaises(ValueError):
            build.write_manifest(self.folder)

    def test_every_connected_tool_ships_in_the_package(self):
        source = "".join(
            path.read_text(encoding="utf-8")
            for path in (build.ROOT / "crates/studio-app/src/tool_jobs").glob("*.rs")
        )
        found = re.findall(r'(?:program: |tool\(root, )"([a-z-]+)"', source)
        named = {f"{name}.exe" for name in found}
        self.assertTrue(named)
        self.assertEqual(named, set(build.TOOLS))

    def test_a_missing_tool_stops_the_build(self):
        dest, binaries = self.root / "package", self.root / "binaries"
        for name in ["bin/python/python.exe", "obs-runtime/bin/64bit/obs.dll"]:
            (dest / name).parent.mkdir(parents=True)
            (dest / name).write_bytes(b"synthetic")
        binaries.mkdir()
        for name in ["logiccut-studio.exe", "logiccut-mcp.exe", *build.TOOLS[:-1]]:
            (binaries / name).write_bytes(b"synthetic")
        with self.assertRaises(FileNotFoundError):
            build.build(binaries, dest)
        self.assertTrue((dest / "bin" / build.TOOLS[0]).is_file())
        self.assertFalse((dest / build.HASH_FILE).exists())

    def test_a_package_never_names_the_builder(self):
        home = Path("C:/Users/Pat Example")
        cases = [
            r"C:\Users\Pat Example\.cargo\registry",
            "c:/users/pat example/x",
            r"C:\\Users\\Pat Example\\x",
        ]
        for text in cases:
            for kind in ("utf-8", "utf-16-le"):
                self.file.write_bytes(b"\0" + text.encode(kind) + b"\0")
                self.assertTrue(build.personal_paths(self.file, home), text)
        # A name that crosses two reads is still found.
        self.file.write_bytes(b"x" * (4 * 1024**2 - 7) + cases[0].encode())
        self.assertTrue(build.personal_paths(self.file, home))
        self.file.write_bytes(rb"cargo\registry C:\Users\Public")
        self.assertFalse(build.personal_paths(self.file, home))
        # The package check itself refuses, and names the file.
        for i in range(2300):
            (self.folder / f"{i}.txt").write_bytes(b"")
        self.file.write_bytes(str(Path.home()).encode())
        build.write_manifest(self.folder)
        with self.assertRaisesRegex(ValueError, "home folder is named inside: sample.exe"):
            build.check(self.folder)

    def test_release_flags_cover_every_personal_folder(self):
        import build_release as release

        home = Path("C:/Users/Pat Example")
        given = release.flags({"RUSTFLAGS": "-C target-cpu=x86-64-v2", "CARGO_HOME": "D:/cargo home"}, home)
        self.assertEqual(given[:2], ["-C", "target-cpu=x86-64-v2"])
        names = [f.rsplit("=", 1)[1] for f in given[2:]]
        self.assertEqual(sorted(names), ["cargo", "home", "rustup", "studio"])
        self.assertLess(names.index("home"), names.index("rustup"))

    def test_failed_hash_leaves_no_partial_list(self):
        with mock.patch.object(
            build, "sha", side_effect=OSError("fixture write failed")
        ):
            with self.assertRaises(OSError):
                build.write_manifest(self.folder)
        self.assertEqual(list(self.folder.iterdir()), [self.file])
        self.assertEqual(set(self.root.iterdir()), {self.out, self.folder})

    def test_no_partial_archive_and_no_clobber(self):
        build.write_manifest(self.folder)
        final = self.out / "fixture.zip"
        with tempfile.TemporaryDirectory(dir=self.out) as work:
            staged = Path(work) / final.name
            self.file.write_bytes(b"changed")
            with self.assertRaisesRegex(ValueError, "Archive verification failed"):
                build.stage_zip(self.folder, staged, final, "fixture")
            self.assertFalse(final.exists())
        self.assertFalse(list(self.out.iterdir()))
        self.file.write_bytes(b"synthetic")
        with tempfile.TemporaryDirectory(dir=self.out) as work:
            staged = Path(work) / final.name
            build.stage_zip(self.folder, staged, final, "fixture")
            digest = hashlib.file_digest
            with final.open("rb") as f:
                before = digest(f, "sha256").hexdigest()
            self.assertTrue(
                final.with_suffix(".zip.sha256").read_text().startswith(before + "  ")
            )
            with self.assertRaises(ValueError):
                build.stage_zip(self.folder, staged, final, "fixture")
            staged.write_bytes(b"incomplete")
            with self.assertRaises(FileExistsError):
                build.publish(staged, final)
            self.assertEqual(staged.read_bytes(), b"incomplete")
        with zipfile.ZipFile(final) as archive:
            self.assertEqual(archive.read("fixture/sample.exe"), b"synthetic")
            self.assertEqual(len(archive.namelist()), 2)


if __name__ == "__main__":
    main()
