"""Exercise stage integrity checks with temporary files and synthetic PE metadata."""

import json
from pathlib import Path
import runpy
import struct
import sys
import tempfile
import tomllib
import unittest
from unittest.mock import patch


SCRIPTS = Path(__file__).resolve().parents[1] / "scripts"
sys.path.insert(0, str(SCRIPTS))
from stage_manifest import TARGET_TRIPLE, check_media_inputs, check_project, project_metadata, sha256, verify_stage
from stage_recovery import stage_recovery


def write_stage(folder: Path) -> None:
    folder.mkdir()
    header = bytearray(64)
    header[:2] = b"MZ"
    struct.pack_into("<I", header, 60, 64)
    (folder / "saola-desktop.exe").write_bytes(header + b"PE\0\0\x64\x86")
    (folder / "fixture.dll").write_bytes(header + b"PE\0\0\x64\x86")
    (folder / "notice.txt").write_text("Fixture notice", encoding="utf-8")
    manifest = {
        "target": TARGET_TRIPLE,
        "files": {path.name: sha256(path) for path in folder.iterdir()},
        "native_runtime": {"binaries": {"saola-desktop.exe": "saola", "fixture.dll": "gstreamer-runtime"}},
        "validation": {"strict_media_shutdown": True},
    }
    (folder / "manifest.json").write_text(json.dumps(manifest), encoding="utf-8")


class StageToolsTests(unittest.TestCase):
    def test_recovery_kit_preserves_stage_and_binds_test_files_to_manifest(self) -> None:
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            stage = root / "stage"
            write_stage(stage)
            manifest_path = stage / "manifest.json"
            metadata = json.loads(manifest_path.read_text(encoding="utf-8"))
            metadata.update(project_metadata(SCRIPTS.parent))
            manifest_path.write_text(json.dumps(metadata), encoding="utf-8")
            digest = sha256(manifest_path)
            test_binary = root / "test.exe"
            test_binary.write_bytes((stage / "saola-desktop.exe").read_bytes() + b"test")
            with self.assertRaisesRegex(ValueError, "manifest SHA-256"):
                stage_recovery(stage, "0" * 64, test_binary, root)
            with self.assertRaisesRegex(ValueError, "desktop test executable"):
                stage_recovery(stage, digest, stage / "saola-desktop.exe", root)
            kit, kit_digest = stage_recovery(stage, digest, test_binary, root)
            verify_stage(stage, digest, require_strict=True)
            report = kit / "recovery-manifest.json"
            self.assertEqual(kit_digest, sha256(report))
            data = json.loads(report.read_text(encoding="utf-8"))
            self.assertEqual(data["stage_manifest_sha256"], digest)
            self.assertFalse((kit / "saola-desktop.exe").exists())
            self.assertEqual(data["files"], {
                "recovery.exe": sha256(test_binary),
                "fixture.dll": sha256(stage / "fixture.dll"),
                "notice.txt": sha256(stage / "notice.txt"),
                "recovery-guest.ps1": sha256(SCRIPTS / "recovery-guest.ps1"),
            })
            for name, expected in data["files"].items():
                self.assertEqual(sha256(kit / name), expected)

    def test_engine_is_pinned_only_in_the_adapter(self) -> None:
        root = SCRIPTS.parent
        tag = project_metadata(root)["servo_release"]
        with (root / "desktop/Cargo.toml").open("rb") as file:
            shell = tomllib.load(file)
        with (root / "desktop/engine/Cargo.toml").open("rb") as file:
            adapter = tomllib.load(file)
        self.assertIn("saola-engine", shell["dependencies"])
        for manifest in [shell, *shell.get("target", {}).values()]:
            self.assertNotIn("servo", manifest.get("dependencies", {}))
        for manifest in [adapter, *adapter["target"].values()]:
            dependency = manifest["dependencies"]["servo"]
            self.assertEqual(dependency["version"], "=" + tag.removeprefix("v"))
            self.assertEqual(dependency["path"], "../../vendor/servo/components/servo")

    def test_project_comparison_rejects_an_old_pin_version_or_release(self) -> None:
        root = SCRIPTS.parent
        current = project_metadata(root)
        check_project(current, root)
        self.assertRegex(current["servo_release"], r"^v\d+\.\d+\.\d+$")
        self.assertRegex(current["servo_revision"], r"^[a-f0-9]{40}$")
        with self.assertRaisesRegex(ValueError, "patched Servo"):
            check_project({**current, "servo_patch_sha256": "old"}, root)
        for field in current:
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, field):
                check_project({**current, field: "old"}, root)

    def test_media_inputs_must_match_each_binary_and_notice(self) -> None:
        with tempfile.TemporaryDirectory() as work:
            inputs = Path(work)
            (inputs / "build").mkdir()
            library = inputs / "build/fixture.dll"
            library.write_bytes(b"fixture")
            notice = inputs / "COPYING"
            notice.write_bytes(b"copyright")
            layout = {"binaries": {"build": ["fixture.dll"]}, "notices": {"fixture/LICENSE": "COPYING"}}
            target = "GStreamer-licenses/fixture/LICENSE"
            files = {"fixture.dll": sha256(library), target: sha256(notice)}
            binaries = {"fixture.dll": "gstreamer-plugin", "saola-desktop.exe": "saola"}
            manifest = {"native_runtime": {"binaries": binaries}, "files": files}
            self.assertEqual(check_media_inputs(manifest, inputs, layout), (1, 1))

            binaries["extra.dll"] = "gstreamer-runtime"
            with self.assertRaisesRegex(ValueError, "Unmapped media files.*extra.dll"):
                check_media_inputs(manifest, inputs, layout)
            del binaries["extra.dll"]
            del files[target]
            with self.assertRaisesRegex(ValueError, "Missing media files.*LICENSE"):
                check_media_inputs(manifest, inputs, layout)
            files[target] = sha256(notice)
            notice.write_bytes(b"changed")
            with self.assertRaisesRegex(ValueError, "SHA-256 mismatch.*LICENSE"):
                check_media_inputs(manifest, inputs, layout)
            library.write_bytes(b"changed")
            with self.assertRaisesRegex(ValueError, "SHA-256 mismatch.*fixture.dll"):
                check_media_inputs(manifest, inputs, layout)

    def test_installed_msvc_runtime_cannot_hide_missing_stage_dependency(self) -> None:
        dependencies = runpy.run_path(str(SCRIPTS / "stage-desktop.py"))["runtime_dependencies"]
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            (root / "System32").mkdir()
            (root / "System32/vcruntime140_1.dll").touch()
            imports = "Import {\n  Name: VCRUNTIME140_1.dll\n}\n"
            with patch("shutil.which", return_value="llvm-readobj"), patch(
                "subprocess.check_output", return_value=imports,
            ), patch.dict("os.environ", {"SystemRoot": str(root)}):
                with self.assertRaisesRegex(ValueError, "VCRUNTIME140_1.dll in the SDK"):
                    dependencies([root / "saola-desktop.exe"], root)

    def test_verifies_hashes_and_rejects_unlisted_or_modified_files(self) -> None:
        with tempfile.TemporaryDirectory() as work:
            stage = Path(work) / "SaoLa"
            write_stage(stage)
            digest = sha256(stage / "manifest.json")
            manifest, verified_digest = verify_stage(stage, digest, require_strict=True)
            self.assertEqual(len(manifest["files"]), 3)
            self.assertEqual(verified_digest, digest)

            unexpected = stage / "unexpected.dll"
            unexpected.touch()
            with self.assertRaisesRegex(ValueError, "unlisted files: unexpected.dll"):
                verify_stage(stage, digest, require_strict=True)
            unexpected.unlink()
            (stage / "notice.txt").write_text("Different notice", encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "SHA-256 mismatch: notice.txt"):
                verify_stage(stage, digest, require_strict=True)

    def test_reference_rejects_reassigned_import_ordinal(self) -> None:
        dependencies = runpy.run_path(str(SCRIPTS / "stage-desktop.py"))["runtime_dependencies"]
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            reference = root / "reference"
            candidate = root / "candidate"
            write_stage(reference)
            write_stage(candidate)
            current_export = "read_sample"

            def read_object(command, **_kwargs):
                file = command[-1]
                if command[1] == "--coff-imports":
                    return "Import {\n  Name: fixture.dll\n  Symbol:  (7)\n}\n" if file.suffix == ".exe" else ""
                name = "read_sample" if file.parent == reference else current_export
                return f"Export {{\n  Ordinal: 7\n  Name: {name}\n  RVA: 0x1000\n}}\n"

            with patch("shutil.which", return_value="llvm-readobj"), patch(
                "subprocess.check_output", side_effect=read_object,
            ), patch.dict("os.environ", {"SystemRoot": str(root)}):
                files, evidence = dependencies([candidate / "saola-desktop.exe"], candidate, reference)
                self.assertEqual(files, [candidate / "fixture.dll"])
                self.assertEqual(evidence["ordinal_imports_compared"], 1)

                current_export = "reset_decoder"
                with self.assertRaisesRegex(ValueError, "ordinal 7 .* from read_sample to reset_decoder"):
                    dependencies([candidate / "saola-desktop.exe"], candidate, reference)


if __name__ == "__main__":
    unittest.main()
