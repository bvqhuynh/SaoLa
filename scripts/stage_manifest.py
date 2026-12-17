"""Verify a SaoLa Windows x64 stage without running its binaries."""

import argparse
import hashlib
import json
from os import stat_result
from pathlib import Path
import re
import stat
import struct
import tomllib


TARGET_TRIPLE = "x86_64-pc-windows-msvc"
MANIFEST_NAME = "manifest.json"


def sha256(path: Path) -> str:
    with path.open("rb") as contents:
        return hashlib.file_digest(contents, "sha256").hexdigest()


def project_metadata(root: Path) -> dict[str, str]:
    with (root / "desktop" / "Cargo.toml").open("rb") as cargo:
        version = tomllib.load(cargo)["package"]["version"]
    return {
        "version": version,
        "servo_revision": (root / "servo-revision.txt").read_text(encoding="ascii").strip(),
        "servo_release": (root / "servo-release.txt").read_text(encoding="ascii").strip(),
    }


def check_project(manifest: dict, root: Path) -> None:
    if any(field.startswith("servo_") and field.endswith("patch_sha256") for field in manifest):
        raise ValueError("Stage declares a patched Servo engine")
    for field, expected in project_metadata(root).items():
        if manifest.get(field) != expected:
            raise ValueError(f"Stage differs from this checkout: {field}")


def require_windows_x64(binary: Path) -> None:
    with binary.open("rb") as file:
        header = file.read(64)
        if len(header) == 64 and header[:2] == b"MZ":
            file.seek(struct.unpack_from("<I", header, 60)[0])
            if file.read(6) == b"PE\x00\x00\x64\x86":
                return
    raise ValueError(f"{binary.name} is not a Windows x64 PE binary")


def is_linked(metadata: stat_result) -> bool:
    return bool(stat.S_ISLNK(metadata.st_mode)
                or getattr(metadata, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT)


def local_paths(root: Path, folder: Path) -> dict[str, Path]:
    """List regular files without following links or Windows reparse points."""
    paths = {}
    seen = set()
    for path in folder.iterdir():
        relative = path.relative_to(root).as_posix()
        key = path.name.casefold()
        if key in seen:
            raise ValueError(f"The stage contains filenames that collide on Windows: {relative}")
        seen.add(key)
        metadata = path.lstat()
        if is_linked(metadata):
            raise ValueError(f"The stage contains a linked entry: {relative}")
        if stat.S_ISDIR(metadata.st_mode):
            paths.update(local_paths(root, path))
        elif stat.S_ISREG(metadata.st_mode):
            paths[relative] = path
        else:
            raise ValueError(f"The stage contains a special file: {relative}")
    return paths


def unique_fields(pairs: list[tuple[str, object]]) -> dict[str, object]:
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"The manifest contains a duplicate field: {key}")
        result[key] = value
    return result


def verify_stage(folder: Path, expected_digest: str | None, require_strict: bool) -> tuple[dict, str]:
    metadata = folder.lstat()
    if is_linked(metadata) or not stat.S_ISDIR(metadata.st_mode):
        raise ValueError("The stage folder must be a regular directory")
    paths = local_paths(folder, folder)
    manifest_path = paths.pop(MANIFEST_NAME, None)
    if manifest_path is None:
        raise ValueError(f"The stage is missing {MANIFEST_NAME}")

    contents = manifest_path.read_bytes()
    manifest_digest = hashlib.sha256(contents).hexdigest()
    if expected_digest is not None and manifest_digest != expected_digest:
        raise ValueError("The manifest SHA-256 does not match the expected value")
    manifest = json.loads(contents, object_pairs_hook=unique_fields)
    if not isinstance(manifest, dict) or manifest.get("target") != TARGET_TRIPLE:
        raise ValueError(f"The stage must target {TARGET_TRIPLE}")
    files = manifest.get("files")
    if not isinstance(files, dict) or not files:
        raise ValueError("The manifest contains no file hashes")
    if missing := files.keys() - paths.keys():
        raise ValueError(f"The stage is missing files: {', '.join(sorted(missing))}")
    if extra := paths.keys() - files.keys():
        raise ValueError(f"The stage contains unlisted files: {', '.join(sorted(extra))}")

    runtime = manifest.get("native_runtime")
    binaries = runtime.get("binaries") if isinstance(runtime, dict) else None
    actual_binaries = {name for name, path in paths.items() if path.suffix.casefold() in {".exe", ".dll"}}
    if not isinstance(binaries, dict) or binaries.keys() != actual_binaries or "saola-desktop.exe" not in binaries:
        raise ValueError("The manifest's native binaries do not match the stage")
    validation = manifest.get("validation")
    if require_strict and (not isinstance(validation, dict) or validation.get("strict_media_shutdown") is not True):
        raise ValueError("The manifest does not record strict media shutdown validation")

    for name, expected in files.items():
        if not isinstance(expected, str) or re.fullmatch(r"[a-f0-9]{64}", expected) is None:
            raise ValueError(f"The manifest contains an invalid SHA-256 for {name}")
        if sha256(paths[name]) != expected:
            raise ValueError(f"SHA-256 mismatch: {name}")
    for name in binaries:
        require_windows_x64(paths[name])
    return manifest, manifest_digest


def check_media_inputs(manifest: dict, inputs: Path, layout: dict) -> tuple[int, int]:
    """Compare the verified stage with independent build outputs and source notices."""
    libraries = {}
    for folder, outputs in layout["binaries"].items():
        for output in outputs:
            name = Path(output).name
            if name in libraries:
                raise ValueError(f"Duplicate media input for {name}")
            libraries[name] = inputs / folder / output
    notices = {f"GStreamer-licenses/{name}": inputs / source for name, source in layout["notices"].items()}
    media = {
        name for name, group in manifest["native_runtime"]["binaries"].items()
        if group in ("gstreamer-runtime", "gstreamer-plugin")
    }
    staged_notices = {name for name in manifest["files"] if name.startswith("GStreamer-licenses/")}
    for expected, staged in ((libraries, media), (notices, staged_notices)):
        if missing := expected.keys() - staged:
            raise ValueError(f"Missing media files in stage: {', '.join(sorted(missing))}")
        if extra := staged - expected.keys():
            raise ValueError(f"Unmapped media files in stage: {', '.join(sorted(extra))}")
        for name, source in expected.items():
            if sha256(source) != manifest["files"][name]:
                raise ValueError(f"Media input SHA-256 mismatch: {name}")
    return len(libraries), len(notices)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path, help="Unpacked SaoLa stage")
    parser.add_argument("--manifest-sha256", help="Expected SHA-256 obtained separately from the stage")
    parser.add_argument("--require-strict-media-shutdown", action="store_true", help="Require the strict validation flag")
    parser.add_argument("--media-inputs", type=Path, help="Compare the Windows media candidate with its build tree")
    parser.add_argument("--check-project", action="store_true", help="Compare the version, Servo release and commit with this checkout")
    args = parser.parse_args()
    expected_digest = args.manifest_sha256
    if expected_digest is not None:
        expected_digest = expected_digest.lower()
        if re.fullmatch(r"[a-f0-9]{64}", expected_digest) is None:
            parser.error("--manifest-sha256 requires 64 hexadecimal digits")
    try:
        manifest, digest = verify_stage(args.folder, expected_digest, args.require_strict_media_shutdown)
        if args.check_project:
            check_project(manifest, Path(__file__).resolve().parents[1])
            print("Matched the desktop version, Servo release and commit")
        if args.media_inputs is not None:
            with Path(__file__).with_name("windows-media-inputs.toml").open("rb") as file:
                libraries, notices = check_media_inputs(manifest, args.media_inputs, tomllib.load(file))
            print(f"Matched {libraries} media DLLs and {notices} source notices")
    except (OSError, ValueError) as error:
        parser.exit(1, f"Stage verification failed: {error}\n")
    print(f"Verified {len(manifest['files'])} staged files for {TARGET_TRIPLE}")
    print(f"Manifest SHA-256 {digest}")


if __name__ == "__main__":
    main()
