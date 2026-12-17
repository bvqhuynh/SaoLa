"""Exercise the native SaoLa binary using Servo's own frame capture."""

import argparse
from datetime import datetime, timedelta, timezone
import errno
import functools
import http.server
from ipaddress import ip_address
import json
import os
from pathlib import Path
import secrets
import shutil
import socket
import ssl
import subprocess
import tempfile
import threading
import time
import wave

from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec
from PIL import Image


ROOT = Path(__file__).resolve().parents[1]
SERVO = ROOT / "vendor" / "servo"
FIXTURE = ROOT / "tests" / "fixtures" / "m0"


class LoopbackServer(http.server.ThreadingHTTPServer):
    # An OS-assigned port can be on Fetch's blocked list. Bind a high port
    # directly and keep the socket open between selection and serving.
    allow_reuse_address = False

    def __init__(self, handler) -> None:
        for _ in range(32):
            try:
                super().__init__(("127.0.0.1", 49152 + secrets.randbelow(16384)), handler)
                return
            except OSError as error:
                if error.errno not in (errno.EADDRINUSE, errno.EACCES):
                    raise
        raise OSError("No available high port for the loopback HTTP fixture")


class UntrustedTlsServer(LoopbackServer):
    def __init__(self, handler, context: ssl.SSLContext) -> None:
        super().__init__(handler)
        self.context = context
        self.rejected_certificate = threading.Event()
        self.accepted_tls = threading.Event()

    def get_request(self):
        connection, address = super().get_request()
        try:
            connection = self.context.wrap_socket(connection, server_side=True)
        except ssl.SSLError as error:
            connection.close()
            reason = error.reason or ""
            if "UNKNOWN_CA" in reason or "CERTIFICATE" in reason:
                self.rejected_certificate.set()
            raise
        self.accepted_tls.set()
        return connection, address


class AttachmentFixture(http.server.BaseHTTPRequestHandler):
    def do_GET(self) -> None:
        if self.path == "/redirect":
            self.send_response(302)
            self.send_header("Location", "/attachment")
            self.end_headers()
            return

        frame_sources = {
            "/frame-blank": "about:blank",
            "/frame-inline": "/inline",
            "/frame-attachment": "/attachment",
            "/frame-cross-attachment": f"http://localhost:{self.server.server_port}/attachment",
        }
        if self.path in frame_sources:
            body = (
                '<!doctype html><title>Frame fixture</title>'
                '<style>html {background: #237b48;} iframe {position: fixed; inset: 0;'
                'width: 100%; height: 100%; border: 0;}</style>'
                f'<iframe title="Fixture" src="{frame_sources[self.path]}"></iframe>'
            ).encode()
            dispositions = ()
        elif self.path in ("/inline", "/attachment", "/duplicate"):
            body = b'<!doctype html><title>Disposition fixture</title><style>html {background: #3c5a78;}</style>'
            dispositions = {
                "/inline": ('inline; filename="attachment.html"',),
                "/attachment": ('AtTaChMeNt ; filename="saola-fixture.html"',),
                "/duplicate": ("inline", "attachment"),
            }[self.path]
        else:
            self.send_error(404)
            return

        self.send_response(200)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        for disposition in dispositions:
            self.send_header("Content-Disposition", disposition)
        self.end_headers()
        self.wfile.write(body)


def fixture_authority(directory: Path) -> tuple[x509.Name, ec.EllipticCurvePrivateKey]:
    issuer = x509.Name([x509.NameAttribute(x509.NameOID.COMMON_NAME, "SaoLa loopback test CA")])
    key = ec.generate_private_key(ec.SECP256R1())
    now = datetime.now(timezone.utc)
    root = (
        x509.CertificateBuilder()
        .subject_name(issuer)
        .issuer_name(issuer)
        .public_key(key.public_key())
        .serial_number(x509.random_serial_number())
        .not_valid_before(now - timedelta(minutes=1))
        .not_valid_after(now + timedelta(days=1))
        .add_extension(x509.BasicConstraints(ca=True, path_length=0), critical=True)
        .sign(key, hashes.SHA256())
    )
    (directory / "test-ca.pem").write_bytes(root.public_bytes(serialization.Encoding.PEM))
    return issuer, key


def fixture_context(
    directory: Path, authority: tuple[x509.Name, ec.EllipticCurvePrivateKey] | None = None,
) -> ssl.SSLContext:
    key = ec.generate_private_key(ec.SECP256R1())
    now = datetime.now(timezone.utc)
    name = x509.Name([x509.NameAttribute(x509.NameOID.COMMON_NAME, "127.0.0.1")])
    issuer, signing_key = authority or (name, key)
    certificate = (
        x509.CertificateBuilder()
        .subject_name(name)
        .issuer_name(issuer)
        .public_key(key.public_key())
        .serial_number(x509.random_serial_number())
        .not_valid_before(now - timedelta(minutes=1))
        .not_valid_after(now + timedelta(days=1))
        .add_extension(x509.SubjectAlternativeName([x509.IPAddress(ip_address("127.0.0.1"))]), False)
        .sign(signing_key, hashes.SHA256())
    )
    certificate_path = directory / "test-certificate.pem"
    key_path = directory / "test-key.pem"
    certificate_path.write_bytes(certificate.public_bytes(serialization.Encoding.PEM))
    key_path.write_bytes(key.private_bytes(
        serialization.Encoding.PEM,
        serialization.PrivateFormat.PKCS8,
        serialization.NoEncryption(),
    ))
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(certificate_path, key_path)
    return context


def capture(
    binary: Path,
    address: str,
    output: Path,
    profile: Path | None = None,
    *,
    environment: dict[str, str] | None = None,
) -> tuple[int, int, int]:
    command = [binary]
    if profile is not None:
        command += ["--profile", profile]
    subprocess.run(
        [*command, "--capture", output, address], cwd=binary.parent,
        env=environment, check=True, timeout=60,
    )
    with Image.open(output) as image:
        rgb = image.convert("RGB")
        return rgb.getpixel((rgb.width // 2, rgb.height // 2))


def test_untrusted_tls(binary: Path, handler, output: Path) -> None:
    context = fixture_context(output)
    with UntrustedTlsServer(handler, context) as server:
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            address = f"https://127.0.0.1:{server.server_port}/index.html"
            pixel = capture(binary, address, output / "tls-error.png")
            if pixel == (35, 123, 72) or server.accepted_tls.is_set():
                raise SystemExit("Servo accepted the self-signed TLS fixture")
            if not server.rejected_certificate.is_set():
                raise SystemExit("The fixture did not observe a TLS certificate rejection")
        finally:
            server.shutdown()
            thread.join()
    print("SaoLa rejected the untrusted loopback certificate")


def prepare_native_tests(binary: Path, output: Path) -> Path:
    # Servo loads its Windows media plugins next to the process executable.
    # Cargo's deps directory has no plugin bundle. Test the selected runtime
    # without modifying it or mixing in plugins installed on the host.
    if not (binary.parent / "gstplayback.dll").is_file():
        raise SystemExit("Native navigation needs a desktop build with GStreamer DLLs beside it")
    build = subprocess.run(
        ["pwsh", "-NoProfile", "-Command",
         "./scripts/desktop.ps1 test -Arguments @('--no-run','--message-format=json-render-diagnostics')"],
        cwd=ROOT, check=True, stdout=subprocess.PIPE, encoding="utf-8",
    )
    executables = []
    for line in build.stdout.splitlines():
        if not line.startswith("{"):
            continue
        message = json.loads(line)
        if (message.get("reason") == "compiler-artifact" and message.get("executable")
                and message["target"]["name"] == "saola-desktop" and message["profile"]["test"]):
            executables.append(Path(message["executable"]))
    if len(executables) != 1:
        raise SystemExit("Expected a single SaoLa desktop test executable")
    bundle = output / "native"
    bundle.mkdir()
    for dll in binary.parent.glob("*.dll"):
        shutil.copyfile(dll, bundle / dll.name)
    tests = bundle / "saola-tests.exe"
    shutil.copyfile(executables[0], tests)
    return tests


class NavigationFixture(http.server.SimpleHTTPRequestHandler):
    def do_GET(self):
        # Servo requests the rest of the file from each new seek offset.
        requested = self.headers.get("Range")
        if self.path != "/seek.mp4" or not requested:
            return super().do_GET()
        data = (Path(self.directory) / "seek.mp4").read_bytes()
        offset = requested.removeprefix("bytes=").removesuffix("-")
        if not offset.isdecimal() or requested != f"bytes={offset}-" or int(offset) >= len(data):
            self.send_error(416)
            return
        start = int(offset)
        self.send_response(206)
        self.send_header("Content-Type", "video/mp4")
        self.send_header("Accept-Ranges", "bytes")
        self.send_header("Content-Length", str(len(data) - start))
        self.send_header("Content-Range", f"bytes {start}-{len(data) - 1}/{len(data)}")
        self.end_headers()
        self.wfile.write(data[start:])


def test_native_navigation(binary: Path, output: Path) -> None:
    tests = prepare_native_tests(binary, output)
    navigation = FIXTURE.parent / "navigation"
    handler = functools.partial(NavigationFixture, directory=navigation)
    frame_requests = []

    class CachedFrame(http.server.SimpleHTTPRequestHandler):
        def end_headers(self):
            if self.path == "/mixed-frame.html":
                frame_requests.append(self.command)
                self.send_header("Cache-Control", "private, max-age=600")
            super().end_headers()

    frame_handler = functools.partial(CachedFrame, directory=navigation)
    authority = fixture_authority(output)
    context = fixture_context(output, authority)
    frame_dir = output / "frame"
    frame_dir.mkdir()
    frame_context = fixture_context(frame_dir, authority)
    with LoopbackServer(handler) as plain, LoopbackServer(handler) as secure, LoopbackServer(frame_handler) as frame:
        secure.socket = context.wrap_socket(secure.socket, server_side=True)
        frame.socket = frame_context.wrap_socket(frame.socket, server_side=True)
        environment = {k: v for k, v in os.environ.items() if not k.upper().startswith(("GST_", "GSTREAMER_"))}
        system = Path(os.environ["SystemRoot"])
        environment.update(
            PATH=os.pathsep.join((str(system / "System32"), str(system))),
            GST_PLUGIN_PATH_1_0="",
            GST_PLUGIN_SYSTEM_PATH_1_0="",
            GST_REGISTRY_1_0=str(output / "native-registry.bin"),
            SAOLA_NAVIGATION_FIXTURE=f"http://127.0.0.1:{plain.server_port}/index.html",
            SAOLA_TEST_TLS_URL=f"https://127.0.0.1:{secure.server_port}/next.html",
            SAOLA_TEST_TLS_ROOT=str(output / "test-ca.pem"),
            SAOLA_TEST_FRAME_PORT=str(frame.server_port),
        )
        servers = (plain, secure, frame)
        threads = [threading.Thread(target=server.serve_forever, daemon=True) for server in servers]
        for thread in threads:
            thread.start()
        try:
            subprocess.run(
                [tests, "--include-ignored", "--test-threads=1"],
                cwd=output, env=environment, check=True,
            )
        finally:
            for server in servers:
                server.shutdown()
            for thread in threads:
                thread.join()
    if frame_requests != ["GET"]:
        raise SystemExit("Expected one HTTPS frame request followed by a cached top-level navigation")
    print("SaoLa verified Vietnamese text, PNG scaling, SVG chart paint, H.264 and VP9 motion, scrolling and animation")
    print("SaoLa verified DOM, CSS, SVG, Canvas and PNG updates, paused seek, tab switching and playback completion")
    print("SaoLa verified HTTPS site information, tabs, history and cached cross-origin frames")


def visited_pages(profile: Path) -> set[str]:
    try:
        library = (profile / "library.json").read_text(encoding="utf-8")
    except FileNotFoundError:
        return set()
    return {page["url"] for page in json.loads(library)["history"]}


def test_site_storage(binary: Path, address: str, output: Path) -> None:
    saved = output / "storage-profile"
    empty = (0, 0, 255)
    restored = (0, 128, 0)
    # Keep the same origin across launches. Only a managed profile may persist.
    for index, (profile, expected) in enumerate([
        (None, empty), (None, empty), (saved, empty), (saved, restored), (None, empty),
    ]):
        pixel = capture(binary, address, output / f"storage-{index}.png", profile)
        if pixel != expected:
            raise SystemExit(f"Unexpected localStorage state on launch {index + 1}: {pixel}")
    print("SaoLa isolated temporary storage and restored the managed profile's localStorage")


def test_profile_recovery(binary: Path, address: str, output: Path, check_deletion_lock: bool) -> None:
    profile = output / "profile"
    first = f"{address}?before-termination"
    second = f"{address}?after-termination"
    process = subprocess.Popen([binary, "--profile", profile, first], cwd=binary.parent)
    try:
        deadline = time.monotonic() + 45
        while True:
            read_error = None
            try:
                if first in visited_pages(profile):
                    break
            except PermissionError as error:
                # Windows can deny a read while the browser replaces the library file.
                read_error = error
            if process.poll() is not None:
                raise SystemExit("SaoLa exited before writing the saved visit") from read_error
            if time.monotonic() >= deadline:
                raise SystemExit("Timed out waiting for SaoLa to save the visit") from read_error
            time.sleep(0.05)
        if check_deletion_lock:
            deletion = subprocess.run(
                [binary, "--delete-profile", profile], cwd=binary.parent,
                capture_output=True, timeout=30,
            )
            if (deletion.returncode == 0
                    or b"the SaoLa profile is currently open" not in deletion.stderr
                    or first not in visited_pages(profile)):
                raise SystemExit("The deletion command did not preserve an active profile")
    finally:
        if process.poll() is None:
            process.kill()
        process.wait(timeout=15)

    rendered = capture(binary, second, output / "profile-recovered.png", profile=profile)
    if rendered != (35, 123, 72) or not {first, second} <= visited_pages(profile):
        raise SystemExit("SaoLa did not recover the saved profile after process termination")
    print("SaoLa reopened the saved profile after abrupt process termination")

    # A damaged preference file may have disabled recording before the interruption.
    # Keep both the readable library and the unreadable file untouched at startup.
    library = profile / "library.json"
    original = library.read_bytes()
    settings = profile / "settings.json"
    damaged = b'{"record_history":false,"search_suggestions":true,'
    settings.write_bytes(damaged)
    rendered = capture(binary, f"{address}?private", output / "profile-private.png", profile)
    if rendered != (35, 123, 72) or library.read_bytes() != original or settings.read_bytes() != damaged:
        raise SystemExit("SaoLa did not preserve the library and unreadable preferences during recovery")
    print("SaoLa paused history recording with unreadable preferences")


def check_interrupted_deletion(binary: Path, profile: Path, output: Path) -> None:
    # A Windows handle without delete sharing blocks removal after the library is gone.
    blocked = profile / "settings.json"
    blocked.write_bytes(b"{}")
    pending = profile / ".saola-delete-pending"
    with blocked.open("rb"):
        deletion = subprocess.run(
            [binary, "--delete-profile", profile], cwd=binary.parent, capture_output=True, timeout=30,
        )
        if (deletion.returncode == 0 or not pending.is_file()
                or (profile / "library.json").exists() or not blocked.is_file()):
            raise SystemExit("The fixture did not interrupt a partially completed deletion")

    frame = output / "interrupted-deletion.png"
    reopening = subprocess.run(
        [binary, "--profile", profile, "--capture", frame, "about:blank"],
        cwd=binary.parent, capture_output=True, timeout=30,
    )
    if (reopening.returncode == 0 or frame.exists() or not pending.exists()
            or b"profile deletion was interrupted" not in reopening.stderr):
        raise SystemExit("The browser did not reject a partially deleted profile")


def test_profile_deletion(binary: Path, address: str, output: Path) -> None:
    profile = output / "profile-to-delete"
    if capture(binary, address, output / "profile-before-deletion.png", profile) != (35, 123, 72):
        raise SystemExit("The deletion fixture did not render")
    if address not in visited_pages(profile):
        raise SystemExit("The deletion fixture did not write history")

    unrelated = profile / "notes.txt"
    unrelated.write_text("preserve", encoding="utf-8")
    if os.name == "nt":
        check_interrupted_deletion(binary, profile, output)
    subprocess.run([binary, "--delete-profile", profile], cwd=binary.parent, check=True, timeout=30)
    removed = ("library.json", "settings.json", "storage", "cache", ".saola-delete-pending")
    if any((profile / name).exists() for name in removed):
        raise SystemExit("Saved profile data remains after deletion")
    if unrelated.read_text(encoding="utf-8") != "preserve":
        raise SystemExit("The deletion changed an unrelated file")
    blank = capture(binary, "about:blank", output / "profile-after-deletion.png", profile)
    if blank != (255, 255, 255) or visited_pages(profile):
        raise SystemExit("The deleted profile did not reopen with empty history")
    if os.name == "nt":
        print("SaoLa refused to reopen a partially deleted profile and completed the retry")
        subprocess.run([binary, "--delete-profile", profile], cwd=binary.parent, check=True, timeout=30)
        if any((profile / name).exists() for name in removed) or unrelated.read_bytes() != b"preserve":
            raise SystemExit("Deleting the reopened profile did not preserve the expected files")
    print("SaoLa deleted the managed profile data and preserved an unrelated file")


def test_media_decode(binary: Path, output: Path, strict_shutdown: bool = False) -> None:
    fixture = output / "media"
    fixture.mkdir()
    with wave.open(str(fixture / "silence.wav"), "wb") as audio:
        audio.setparams((1, 2, 8000, 0, "NONE", "not compressed"))
        audio.writeframes(bytes(16000))
    for name in ("silence-aac.m4a", "silence-vorbis.ogg", "red-h264.mp4", "red-vp9.webm"):
        shutil.copyfile(FIXTURE / name, fixture / name)
    (fixture / "index.html").write_text(
        """<!doctype html><title>Audio decode fixture</title>
<style>html {background: #9b2424;}</style>
<audio preload="auto"></audio>
<script>
const audio = document.querySelector("audio");
const codec = location.search.slice(1);
const source = {wav: "silence.wav", aac: "silence-aac.m4a", vorbis: "silence-vorbis.ogg"};
audio.onloadeddata = () => {
    const durationMatches = (codec !== "wav" || audio.duration === 1)
        && (codec !== "aac" || (audio.duration > 0 && audio.duration < 0.3));
    if (durationMatches && audio.readyState >= HTMLMediaElement.HAVE_CURRENT_DATA) {
        document.documentElement.style.background = "#237b48";
    }
};
audio.src = source[codec];
</script>""",
        encoding="utf-8",
    )
    (fixture / "video.html").write_text(
        """<!doctype html><title>Video decode fixture</title>
<style>html {background: #9b2424;}</style>
<video muted preload="auto"></video>
<canvas width="96" height="64" hidden></canvas>
<script>
const video = document.querySelector("video");
video.onloadeddata = () => {
    const ctx = document.querySelector("canvas").getContext("2d");
    ctx.drawImage(video, 0, 0);
    const [r, g, b] = ctx.getImageData(48, 32, 1, 1).data;
    if (video.videoWidth === 96 && video.videoHeight === 64 && r > 180 && g < 50 && b < 50) {
        document.documentElement.style.background = "#237b48";
    }
};
video.src = location.search === "?vp9" ? "red-vp9.webm" : "red-h264.mp4";
</script>""",
        encoding="utf-8",
    )
    handler = functools.partial(http.server.SimpleHTTPRequestHandler, directory=fixture)
    environment = None
    if strict_shutdown:
        environment = dict(os.environ)
        environment["G_DEBUG"] = ",".join(filter(None, (os.environ.get("G_DEBUG"), "fatal-criticals")))
    with LoopbackServer(handler) as server:
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            origin = f"http://127.0.0.1:{server.server_port}"
            cases = {
                "wav": "index.html?wav",
                "aac": "index.html?aac",
                "vorbis": "index.html?vorbis",
                "h.264": "video.html",
                "vp9": "video.html?vp9",
            }
            for codec, route in cases.items():
                rendered = capture(
                    binary, f"{origin}/{route}", output / f"media-{codec}.png",
                    environment=environment,
                )
                if rendered != (35, 123, 72):
                    raise SystemExit(f"The browser did not decode the {codec.upper()} fixture")
        finally:
            server.shutdown()
            thread.join()
    print("SaoLa decoded the loopback WAV, AAC, Vorbis, H.264, and VP9 fixtures through GStreamer")


def test_media_dtls(binary: Path, sdk: Path, output: Path) -> None:
    fixture = output / "dtls"
    fixture.mkdir()
    for library in binary.parent.glob("*.dll"):
        shutil.copyfile(library, fixture / library.name)
    launcher = fixture / "gst-launch-1.0.exe"
    shutil.copyfile(sdk / "bin" / launcher.name, launcher)
    shutil.copyfile(sdk / "lib" / "gstreamer-1.0" / "gstudp.dll", fixture / "gstudp.dll")

    with (
        socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as client,
        socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as server,
    ):
        client.bind(("127.0.0.1", 0))
        server.bind(("127.0.0.1", 0))
        client_port, server_port = client.getsockname()[1], server.getsockname()[1]

    environment = {
        key: value for key, value in os.environ.items()
        if not key.upper().startswith(("GST_", "GSTREAMER_"))
    }
    windows = Path(os.environ["SystemRoot"])
    environment.update(
        PATH=os.pathsep.join((str(windows / "System32"), str(windows))),
        GST_PLUGIN_PATH_1_0=str(fixture),
        GST_PLUGIN_SYSTEM_PATH_1_0="",
        GST_REGISTRY_1_0=str(fixture / "registry.bin"),
    )
    command = [
        launcher, "-v",
        "udpsrc", "address=127.0.0.1", f"port={client_port}", "!",
        "dtlsdec", "connection-id=client", "!", "fakesink", "sync=false", "async=false",
        "udpsrc", "address=127.0.0.1", f"port={server_port}", "!",
        "dtlsdec", "connection-id=server", "!",
        "filesink", "location=received.bin", "sync=false", "async=false", "buffer-mode=unbuffered",
        "fdsrc", "fd=0", "blocksize=64", "!",
        "dtlsenc", "name=fixture_client", "connection-id=client", "is-client=true", "!",
        "udpsink", "host=127.0.0.1", f"port={server_port}", "sync=false", "async=false",
        "dtlsenc", "name=fixture_server", "connection-id=server", "!",
        "udpsink", "host=127.0.0.1", f"port={client_port}", "sync=false", "async=false",
    ]
    payload = b"SaoLa DTLS fixture"
    log_path = fixture / "dtls.log"
    received = fixture / "received.bin"
    with log_path.open("wb") as log:
        process = subprocess.Popen(
            command, cwd=fixture, env=environment, stdin=subprocess.PIPE,
            stdout=log, stderr=subprocess.STDOUT,
        )
        try:
            deadline = time.monotonic() + 20
            sent = False
            while process.poll() is None and time.monotonic() < deadline:
                if not sent:
                    log_bytes = log_path.read_bytes()
                    if all(
                        b":" + endpoint + b": connection-state = connected" in log_bytes
                        for endpoint in (b"fixture_client", b"fixture_server")
                    ):
                        process.stdin.write(payload)
                        process.stdin.flush()
                        sent = True
                if sent and received.exists() and received.stat().st_size >= len(payload):
                    if received.read_bytes() != payload:
                        raise SystemExit("GStreamer returned an unexpected DTLS payload")
                    print("GStreamer's staged DTLS plugin transferred the loopback payload")
                    return
                time.sleep(0.1)
        finally:
            if process.poll() is None:
                process.terminate()
            process.wait(timeout=10)
            process.stdin.close()
    log_lines = log_path.read_text(encoding="utf-8", errors="replace").splitlines()
    errors = [line for line in log_lines if "ERROR" in line]
    raise SystemExit("GStreamer did not transfer the loopback DTLS payload\n" + "\n".join(errors[-5:]))


def test_attachment_navigation(binary: Path, output: Path) -> None:
    with LoopbackServer(AttachmentFixture) as server:
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            origin = f"http://127.0.0.1:{server.server_port}"
            inline = capture(binary, f"{origin}/inline", output / "inline.png")
            if inline != (60, 90, 120):
                raise SystemExit(f"The inline attachment control did not render: {inline}")

            failures = []
            for route in ("attachment", "redirect", "duplicate"):
                path = output / f"blocked-{route}.png"
                result = subprocess.run(
                    [binary, "--capture", path, f"{origin}/{route}"],
                    cwd=binary.parent, capture_output=True, text=True, timeout=60,
                )
                if (result.returncode == 0 or path.exists()
                        or "Navigation stopped before a page could be captured." not in result.stderr):
                    failures.append(route)

            frame_blank = capture(binary, f"{origin}/frame-blank", output / "frame-blank.png")
            frame_inline = capture(binary, f"{origin}/frame-inline", output / "frame-inline.png")
            if frame_blank == inline or frame_inline != inline:
                raise SystemExit("The inline iframe control did not render")
            for route in ("frame-attachment", "frame-cross-attachment"):
                rendered = capture(binary, f"{origin}/{route}", output / f"{route}.png")
                if rendered != frame_blank:
                    failures.append(route)
            if failures:
                raise SystemExit(f"Attachment navigation failed for {', '.join(failures)}")
        finally:
            server.shutdown()
            thread.join()
    print("SaoLa stopped direct, redirected, duplicate-header, and iframe attachment navigations")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--binary", type=Path, default=SERVO / "target/debug/saola-desktop.exe"
    )
    parser.add_argument("--tls", action="store_true", help="Check rejection of an untrusted loopback certificate")
    parser.add_argument("--native-navigation", action="store_true", help="Run the Windows display tests with HTTP and HTTPS fixtures")
    parser.add_argument("--profile-recovery", action="store_true", help="Reopen a test profile after terminating its browser process")
    parser.add_argument("--profile-deletion", action="store_true", help="Delete a temporary saved profile and reopen it")
    parser.add_argument("--attachments", action="store_true", help="Check that attachments cannot become documents")
    parser.add_argument("--media", action="store_true", help="Decode loopback WAV, AAC, Vorbis, H.264, and VP9 fixtures through GStreamer")
    parser.add_argument("--strict-media-shutdown", action="store_true", help="Run media checks and fail on GLib criticals")
    parser.add_argument("--dtls-sdk", type=Path, help="Test staged DTLS using gst-launch and gstudp from the specified SDK")
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    handler = functools.partial(http.server.SimpleHTTPRequestHandler, directory=FIXTURE)

    with tempfile.TemporaryDirectory(prefix="saola-smoke-") as scratch:
        output = Path(scratch)
        blank = capture(binary, "about:blank", output / "blank.png")
        if blank != (255, 255, 255):
            raise SystemExit(f"Unexpected pixel from about:blank: {blank}")

        with LoopbackServer(handler) as server:
            thread = threading.Thread(target=server.serve_forever, daemon=True)
            thread.start()
            try:
                address = f"http://127.0.0.1:{server.server_port}/index.html"
                rendered = capture(binary, address, output / "fixture.png")
                if args.profile_recovery:
                    test_profile_recovery(binary, address, output, args.profile_deletion)
                    test_site_storage(binary, f"http://127.0.0.1:{server.server_port}/storage.html", output)
                if args.profile_deletion:
                    test_profile_deletion(binary, address, output)
            finally:
                server.shutdown()
                thread.join()

        if rendered != (35, 123, 72):
            raise SystemExit(f"Unexpected pixel from the JavaScript fixture: {rendered}")
        if args.tls:
            test_untrusted_tls(binary, handler, output)
        if args.native_navigation:
            test_native_navigation(binary, output)
        if args.attachments:
            test_attachment_navigation(binary, output)
        if args.media or args.strict_media_shutdown:
            test_media_decode(binary, output, args.strict_media_shutdown)
        if args.dtls_sdk:
            test_media_dtls(binary, args.dtls_sdk.resolve(strict=True), output)
    print("SaoLa rendered about:blank and the loopback JavaScript fixture")


if __name__ == "__main__":
    main()
