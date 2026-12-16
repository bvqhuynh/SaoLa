"""Build the pinned native SQLite for SaoLa's Windows x64 Cargo commands."""

import hashlib
import io
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from urllib.request import urlopen
from zipfile import ZipFile


AMALGAMATION = "sqlite-amalgamation-3550000"
ARCHIVE_SHA3_256 = "d1ae05ff834bde94ce8d795034d3727ea12fae09711b96703539ba580b824214"
SOURCE_SHA3_256 = "0ec0baba5c3f7d2a1b50193495f90d4336bf218d7d10ee29af0c7dedf16d3156"

# Keep the features from libsqlite3-sys's bundled Windows build.
DEFINES = (
    "SQLITE_CORE",
    "SQLITE_DEFAULT_FOREIGN_KEYS=1",
    "SQLITE_ENABLE_API_ARMOR",
    "SQLITE_ENABLE_COLUMN_METADATA",
    "SQLITE_ENABLE_DBSTAT_VTAB",
    "SQLITE_ENABLE_FTS3",
    "SQLITE_ENABLE_FTS3_PARENTHESIS",
    "SQLITE_ENABLE_FTS5",
    "SQLITE_ENABLE_JSON1",
    "SQLITE_ENABLE_LOAD_EXTENSION=1",
    "SQLITE_ENABLE_MEMORY_MANAGEMENT",
    "SQLITE_ENABLE_RTREE",
    "SQLITE_ENABLE_STAT4",
    "SQLITE_SOUNDEX",
    "SQLITE_THREADSAFE=1",
    "SQLITE_USE_URI",
    "HAVE_USLEEP=1",
    "HAVE_ISNAN",
    "_POSIX_THREAD_SAFE_FUNCTIONS",
)
CLANG_FLAGS = ("/nologo", "/c", "/O2", "/MD", "--target=x86_64-pc-windows-msvc")


def source_code() -> bytes:
    with urlopen(f"https://www.sqlite.org/2026/{AMALGAMATION}.zip", timeout=60) as response:
        archive_bytes = response.read()
    if hashlib.sha3_256(archive_bytes).hexdigest() != ARCHIVE_SHA3_256:
        raise ValueError("SQLite archive SHA3-256 mismatch")
    with ZipFile(io.BytesIO(archive_bytes)) as archive:
        code = archive.read(f"{AMALGAMATION}/sqlite3.c")
    if hashlib.sha3_256(code).hexdigest() != SOURCE_SHA3_256:
        raise ValueError("SQLite amalgamation SHA3-256 mismatch")
    return code


def sqlite_library() -> Path:
    root = Path(__file__).resolve().parents[1]
    recipe = "\n".join((SOURCE_SHA3_256, *CLANG_FLAGS, *DEFINES))
    cached = root / ".saola" / "sqlite-win64" / hashlib.sha256(recipe.encode()).hexdigest()[:16]
    library = cached / "sqlite3.lib"
    if library.is_file():
        return library

    cached.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=cached) as workspace:
        work = Path(workspace)
        source = work / "sqlite3.c"
        obj = work / "sqlite3.obj"
        output = work / library.name
        source.write_bytes(source_code())
        subprocess.run(
            ["clang-cl.exe", *CLANG_FLAGS, *(f"/D{flag}" for flag in DEFINES), f"/Fo{obj}", source],
            check=True,
        )
        subprocess.run(["llvm-lib.exe", "/nologo", f"/OUT:{output}", obj], check=True)
        try:
            output.replace(library)
        except PermissionError:
            if not library.is_file():
                raise
    return library


def main() -> int:
    environment = dict(os.environ)
    environment.update(
        LIBSQLITE3_SYS_USE_PKG_CONFIG="1",
        SQLITE3_LIB_DIR=str(sqlite_library().parent),
        SQLITE3_NO_PKG_CONFIG="1",
        SQLITE3_STATIC="1",
    )
    return subprocess.run(sys.argv[1:], env=environment).returncode


if __name__ == "__main__":
    raise SystemExit(main())
