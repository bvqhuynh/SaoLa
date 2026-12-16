"""Prepare a private Windows recovery kit without modifying the browser stage."""

import argparse
import json
from pathlib import Path
import shutil
from tempfile import TemporaryDirectory

from stage_manifest import check_project, require_windows_x64, sha256, verify_stage

ROOT = Path(__file__).resolve().parents[1]


def stage_recovery(stage: Path, digest: str, test_binary: Path, destination: Path) -> tuple[Path, str]:
    manifest, verified = verify_stage(stage, digest.lower(), require_strict=True)
    check_project(manifest, ROOT)
    require_windows_x64(test_binary)
    if test_binary.samefile(stage / "saola-desktop.exe"):
        raise ValueError("Pass the desktop test executable reported by cargo test --no-run")

    destination.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(prefix=".guest-recovery-", dir=destination) as scratch:
        kit = Path(scratch) / "kit"
        kit.mkdir()
        files = {}

        def copy(source: Path, name: str, expected: str) -> None:
            target = kit / name
            target.parent.mkdir(parents=True, exist_ok=True)
            if target.exists():
                raise ValueError(f"Duplicate recovery file: {name}")
            shutil.copyfile(source, target)
            if sha256(target) != expected:
                raise ValueError(f"Recovery file changed during copy: {name}")
            files[name] = expected

        for name, expected in manifest["files"].items():
            if name == "saola-desktop.exe":
                continue
            if name.lower().endswith(".exe"):
                raise ValueError(f"Unexpected executable in browser stage: {name}")
            copy(stage / name, name, expected)
        copy(test_binary, "recovery.exe", sha256(test_binary))
        runner = ROOT / "scripts" / "recovery-guest.ps1"
        copy(runner, runner.name, sha256(runner))
        report = {
            "purpose": "Private synthetic guest tests only",
            "stage_manifest_sha256": verified,
            "files": files,
        }
        report_path = kit / "recovery-manifest.json"
        report_path.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
        report_digest = sha256(report_path)
        output = destination / kit.parent.name.removeprefix(".")
        kit.rename(output)
        return output, report_digest


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stage", type=Path)
    parser.add_argument("--manifest-sha256", required=True)
    parser.add_argument("--test-binary", type=Path, required=True)
    args = parser.parse_args()
    try:
        folder, digest = stage_recovery(args.stage, args.manifest_sha256, args.test_binary, ROOT / ".saola")
    except (OSError, ValueError) as error:
        parser.exit(1, f"Recovery staging failed: {error}\n")
    print(f"Private recovery kit at {folder}")
    print(f"Recovery manifest SHA-256 {digest}")
    print(f"Runner SHA-256 {sha256(folder / 'recovery-guest.ps1')}")


if __name__ == "__main__":
    main()
