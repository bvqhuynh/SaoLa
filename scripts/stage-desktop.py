"""Stage and smoke-test a local Windows x64 development build of SaoLa."""

import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory
import tomllib

ROOT = Path(__file__).resolve().parents[1]
SERVO = ROOT / "vendor" / "servo"
WINDOWS_DLLS = (
    "api-ms-win-crt-runtime-l1-1-0.dll",
    "libEGL.dll",
    "libGLESv2.dll",
    "msvcp140.dll",
    "vcruntime140.dll",
)
SERVO_NOTICES = {
    "Servo-LICENSE": "LICENSE",
    "Servo-LICENSE-WHATWG": "LICENSE_WHATWG_SPECS",
    "Servo-third-party-licenses.html": "resources/resource_protocol/license.html",
}


def runtime_files() -> list[str]:
    sys.path[:0] = [str(SERVO / "python"), str(SERVO / "python" / "mach")]
    from servo.gstreamer import windows_dlls, windows_plugins

    return sorted({"saola-desktop.exe", *WINDOWS_DLLS, *windows_dlls(), *windows_plugins()})


def smoke_isolated_runtime(folder: Path, work: Path) -> None:
    environment = {
        key: value
        for key, value in os.environ.items()
        if not key.upper().startswith(("GST_", "GSTREAMER_"))
    }
    system_root = Path(os.environ["SystemRoot"])
    environment.update(
        PATH=os.pathsep.join((str(system_root / "System32"), str(system_root))),
        GST_PLUGIN_PATH_1_0="",
        GST_PLUGIN_SYSTEM_PATH_1_0="",
        GST_REGISTRY_1_0=str(work / "gstreamer-registry.bin"),
    )
    subprocess.run(
        [
            sys.executable,
            ROOT / "scripts" / "smoke-desktop.py",
            "--binary",
            folder / "saola-desktop.exe",
            "--tls",
            "--attachments",
            "--profile-recovery",
        ],
        cwd=folder,
        env=environment,
        check=True,
        timeout=240,
    )


def sha256(path: Path) -> str:
    with path.open("rb") as contents:
        return hashlib.file_digest(contents, "sha256").hexdigest()


def main() -> None:
    if sys.platform != "win32":
        raise SystemExit("The development staging command requires Windows x64")

    target = Path(os.environ.get("CARGO_TARGET_DIR", SERVO / "target")) / "debug"
    output = ROOT / ".saola" / "stage"
    output.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(prefix=".saola-windows-x64-", dir=output) as workspace:
        work = Path(workspace)
        folder = work / "SaoLa"
        folder.mkdir()
        for name in runtime_files():
            shutil.copyfile(target / name, folder / name)
        for name, source in SERVO_NOTICES.items():
            shutil.copyfile(SERVO / source, folder / name)
        shutil.copyfile(ROOT / "desktop/assets/fonts/NotoSans-OFL.txt", folder / "NotoSans-OFL.txt")

        smoke_isolated_runtime(folder, work)
        version = tomllib.loads((ROOT / "desktop" / "Cargo.toml").read_text(encoding="utf-8"))["package"]["version"]
        reported = subprocess.check_output([folder / "saola-desktop.exe", "--version"], cwd=folder, text=True)
        if reported.strip() != f"SaoLa {version}":
            raise ValueError("The staged executable version does not match Cargo.toml")
        patch = ROOT / "patches" / "servo" / "attachment-navigation.patch"
        manifest = {
            "purpose": "local development and testing",
            "target": "x86_64-pc-windows-msvc",
            "version": version,
            "servo_revision": (ROOT / "servo-revision.txt").read_text().strip(),
            "servo_patch_sha256": sha256(patch),
            "files": {file.name: sha256(file) for file in sorted(folder.iterdir())},
        }
        (folder / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
        destination = output / work.name.removeprefix(".")
        folder.rename(destination)
        print(f"Staged SaoLa development build at {destination}")


if __name__ == "__main__":
    main()
