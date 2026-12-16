"""Stage and smoke-test a local Windows x64 development build of SaoLa."""

import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory

from stage_manifest import MANIFEST_NAME, TARGET_TRIPLE, project_metadata, require_windows_x64, sha256, verify_stage

ROOT = Path(__file__).resolve().parents[1]
SERVO = ROOT / "vendor" / "servo"
ANGLE_DLLS = ("libEGL.dll", "libGLESv2.dll")
WINDOWS_RUNTIME_DLLS = (
    "api-ms-win-crt-runtime-l1-1-0.dll",
    "msvcp140.dll",
    "vcruntime140.dll",
)
SERVO_NOTICES = {
    "Servo-LICENSE": "LICENSE",
    "Servo-LICENSE-WHATWG": "LICENSE_WHATWG_SPECS",
    "Servo-third-party-licenses.html": "resources/resource_protocol/license.html",
}


def coff_exports(llvm_readobj: str, library: Path) -> dict[str, str]:
    output = subprocess.check_output([llvm_readobj, "--coff-exports", library], text=True)
    symbols = {}
    for ordinal, name, address, forwarder in re.findall(
        r"^Export \{\n  Ordinal: (\d+)\n  Name: ([^\n]*)\n(?:  RVA: (0x[0-9a-fA-F]+)|  ForwardedTo: ([^\n]+))",
        output, re.MULTILINE,
    ):
        if forwarder or int(address, 16):
            name = name.strip()
            symbols[f"#{ordinal}"] = name or forwarder
            if name:
                symbols[name] = name
    return symbols


def runtime_dependencies(
    roots: list[Path], library_dir: Path, reference_stage: Path | None = None,
) -> tuple[list[Path], dict]:
    llvm_readobj = shutil.which("llvm-readobj")
    if not llvm_readobj:
        raise ValueError("LLVM llvm-readobj is required to check an alternate GStreamer runtime")
    libraries = {file.name.casefold(): file for file in library_dir.glob("*.dll") if file.is_file()}
    windows = Path(os.environ["SystemRoot"]) / "System32"
    pending = list(roots)
    root_files = {file.name.casefold(): file for file in roots}
    inspected = set(root_files)
    exports: dict[str, dict[str, str]] = {}
    reference_files = {}
    reference_exports: dict[str, dict[str, str]] = {}
    reference_hashes = {}
    reference_digest = None
    if reference_stage is not None:
        reference_manifest, reference_digest = verify_stage(reference_stage, expected_digest=None, require_strict=False)
        reference_files = {name.casefold(): name for name in reference_manifest["native_runtime"]["binaries"]}
        reference_hashes = reference_manifest["files"]
    media = []
    checked_ordinals = 0
    while pending:
        binary = pending.pop()
        imports = subprocess.check_output([llvm_readobj, "--coff-imports", binary], text=True)
        comparable = None
        for name, block in re.findall(
            r"^(?:Delay)?Import \{\n  Name: ([^\n]+)\n(.*?)^\}", imports, re.MULTILINE | re.DOTALL,
        ):
            if Path(name).name != name:
                raise ValueError(f"{binary.name} imports a DLL by path rather than filename")
            key = name.casefold()
            library = root_files.get(key) or libraries.get(key)
            if library:
                if key not in exports:
                    exports[key] = coff_exports(llvm_readobj, library)
                needed = {symbol.strip() or f"#{ordinal}" for symbol, ordinal in re.findall(
                    r"^ +Symbol: (.*?) \((\d+)\)$", block, re.MULTILINE,
                )}
                if missing := needed - exports[key].keys():
                    raise ValueError(f"{name} lacks exports required by {binary.name}: {', '.join(sorted(missing))}")
                ordinals = {symbol for symbol in needed if symbol.startswith("#")}
                if reference_stage is not None and key in reference_files and ordinals:
                    if comparable is None:
                        old_binary = reference_files.get(binary.name.casefold())
                        comparable = old_binary is not None and sha256(binary) == reference_hashes[old_binary]
                    if comparable:
                        if key not in reference_exports:
                            reference_exports[key] = coff_exports(llvm_readobj, reference_stage / reference_files[key])
                        for ordinal in sorted(ordinals):
                            previous = reference_exports[key].get(ordinal)
                            if not previous:
                                continue
                            checked_ordinals += 1
                            if previous != exports[key][ordinal]:
                                current = exports[key][ordinal] or "unnamed"
                                raise ValueError(
                                    f"{name} changed ordinal {ordinal[1:]} used by {binary.name} "
                                    f"from {previous} to {current}"
                                )
            if key in inspected:
                continue
            inspected.add(key)
            if library:
                media.append(library)
                pending.append(library)
            elif key == "vcruntime140_1.dll":
                raise ValueError(f"{binary.name} requires {name} in the SDK for a portable stage")
            elif not key.startswith(("api-ms-win-", "ext-ms-win-")) and not (windows / name).is_file():
                raise ValueError(f"{binary.name} requires {name}, which the selected runtime does not supply")
    if reference_stage is None:
        return sorted(media), {}
    if not checked_ordinals:
        raise ValueError("The reference stage supplied no comparable ordinal imports")
    return sorted(media), {
        "ordinal_reference_manifest_sha256": reference_digest,
        "ordinal_imports_compared": checked_ordinals,
    }


def media_file_versions(folder: Path, binaries: dict[str, str]) -> dict[str, dict[str, str]]:
    powershell = Path(os.environ["SystemRoot"]) / "System32" / "WindowsPowerShell" / "v1.0" / "powershell.exe"
    script = """
    $ErrorActionPreference = 'Stop'
    [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
    $versions = @{}
    foreach ($file in Get-ChildItem -LiteralPath . -Filter '*.dll' -File) {
        $info = $file.VersionInfo
        if ($info.FileVersion -or $info.ProductVersion) {
            $versions[$file.Name] = @{
                file_version = ([string]$info.FileVersion).Trim()
                product_version = ([string]$info.ProductVersion).Trim()
            }
        }
    }
    ConvertTo-Json -InputObject $versions -Compress
    """
    output = subprocess.check_output(
        [powershell, "-NoProfile", "-NonInteractive", "-Command", script],
        cwd=folder,
        encoding="utf-8",
        creationflags=subprocess.CREATE_NO_WINDOW,
    )
    versions = json.loads(output)
    return {
        name: versions[name]
        for name, group in sorted(binaries.items())
        if group.startswith("gstreamer-") and name in versions
    }


def stage_runtime(
    folder: Path, target: Path, alternate_runtime: Path | None, reference_stage: Path | None,
) -> tuple[dict, dict]:
    sys.path[:0] = [str(SERVO / "python"), str(SERVO / "python" / "mach")]
    from servo import platform
    from servo.gstreamer import windows_dlls, windows_plugins
    from servo.platform.build_target import BuildTarget

    gst_root = alternate_runtime
    if gst_root is None:
        selected_root = platform.get().gstreamer_root(BuildTarget.from_triple(TARGET_TRIPLE))
        if not selected_root:
            raise ValueError("Servo could not find its Windows x64 GStreamer runtime")
        gst_root = Path(selected_root)
    metadata = gst_root / "lib" / "pkgconfig" / "gstreamer-1.0.pc"
    gst_version = next(
        (line.removeprefix("Version:").strip() for line in metadata.read_text(encoding="utf-8").splitlines()
         if line.startswith("Version:")),
        "",
    )
    if not gst_version:
        raise ValueError("The selected GStreamer SDK has no version in its pkg-config metadata")

    plugin_dir = gst_root / "lib" / "gstreamer-1.0"
    plugins = windows_plugins()
    libraries = windows_dlls()
    ordinal_validation = {}
    if alternate_runtime is not None:
        roots = [target / name for name in ("saola-desktop.exe", *ANGLE_DLLS, *WINDOWS_RUNTIME_DLLS)]
        roots.extend(plugin_dir / name for name in plugins)
        dependencies, ordinal_validation = runtime_dependencies(roots, gst_root / "bin", reference_stage)
        libraries = [file.name for file in dependencies]

    binaries = {}
    groups = (
        ("saola", target, ("saola-desktop.exe",)),
        ("angle", target, ANGLE_DLLS),
        ("windows-runtime", target, WINDOWS_RUNTIME_DLLS),
        ("gstreamer-runtime", gst_root / "bin", libraries),
        ("gstreamer-plugin", plugin_dir, plugins),
    )
    for component, directory, names in groups:
        for name in names:
            if name in binaries:
                raise ValueError(f"Runtime file {name} appears in multiple component lists")
            source = directory / name
            require_windows_x64(source)
            shutil.copyfile(source, folder / name)
            binaries[name] = "windows-runtime" if name.casefold() == "vcruntime140_1.dll" else component

    shutil.copytree(gst_root / "share" / "licenses", folder / "GStreamer-licenses")
    return {
        "selection": "servo-default" if alternate_runtime is None else "alternate-runtime",
        "gstreamer_sdk_version": gst_version,
        "binaries": dict(sorted(binaries.items())),
        "media_file_versions": media_file_versions(folder, binaries),
    }, ordinal_validation


def smoke_isolated_runtime(folder: Path, work: Path, strict_media_shutdown: bool) -> None:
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
            "--profile-deletion",
            "--strict-media-shutdown" if strict_media_shutdown else "--media",
        ],
        cwd=folder,
        env=environment,
        check=True,
        timeout=240,
    )


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--gstreamer-runtime", type=Path, help="Stage and test an alternate Windows GStreamer SDK")
    parser.add_argument("--reference-stage", type=Path, help="Check ordinal mappings against an existing verified stage")
    parser.add_argument("--strict-media-shutdown", action="store_true", help="Fail the media smoke test on GLib criticals")
    arguments = parser.parse_args()
    if arguments.reference_stage is not None and arguments.gstreamer_runtime is None:
        parser.error("--reference-stage requires --gstreamer-runtime")
    if sys.platform != "win32":
        raise SystemExit("The development staging command requires Windows x64")

    target = Path(os.environ.get("CARGO_TARGET_DIR", SERVO / "target")) / "debug"
    output = ROOT / ".saola" / "stage"
    output.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(prefix=".saola-windows-x64-", dir=output) as workspace:
        work = Path(workspace)
        folder = work / "SaoLa"
        folder.mkdir()
        runtime, ordinal_validation = stage_runtime(folder, target, arguments.gstreamer_runtime, arguments.reference_stage)
        for name, source in SERVO_NOTICES.items():
            shutil.copyfile(SERVO / source, folder / name)
        shutil.copyfile(ROOT / "desktop/assets/fonts/NotoSans-OFL.txt", folder / "NotoSans-OFL.txt")

        smoke_isolated_runtime(folder, work, arguments.strict_media_shutdown)
        project = project_metadata(ROOT)
        reported = subprocess.check_output([folder / "saola-desktop.exe", "--version"], cwd=folder, text=True)
        if reported.strip() != f"SaoLa {project['version']}":
            raise ValueError("The staged executable version does not match Cargo.toml")
        manifest = {
            "purpose": "local development and testing",
            "target": TARGET_TRIPLE,
            **project,
            "native_runtime": runtime,
            "validation": {
                "strict_media_shutdown": arguments.strict_media_shutdown,
                **ordinal_validation,
            },
            "files": {
                file.relative_to(folder).as_posix(): sha256(file)
                for file in sorted(folder.rglob("*")) if file.is_file()
            },
        }
        manifest_path = folder / MANIFEST_NAME
        manifest_path.write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
        destination = output / work.name.removeprefix(".")
        manifest_digest = sha256(manifest_path)
        folder.rename(destination)
        print(f"Staged SaoLa development build at {destination}")
        print(f"Manifest SHA-256 {manifest_digest}")


if __name__ == "__main__":
    main()
