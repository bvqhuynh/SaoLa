"""Exercise the native SaoLa binary using Servo's own frame capture."""

import argparse
from datetime import datetime, timedelta, timezone
import functools
import http.server
from ipaddress import ip_address
import json
from pathlib import Path
import ssl
import subprocess
import tempfile
import threading
import time

from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec
from PIL import Image


ROOT = Path(__file__).resolve().parents[1]
SERVO = ROOT / "vendor" / "servo"
FIXTURE = ROOT / "tests" / "fixtures" / "m0"


class UntrustedTlsServer(http.server.ThreadingHTTPServer):
    def __init__(self, handler, context: ssl.SSLContext) -> None:
        super().__init__(("127.0.0.1", 0), handler)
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


def untrusted_context(directory: Path) -> ssl.SSLContext:
    key = ec.generate_private_key(ec.SECP256R1())
    now = datetime.now(timezone.utc)
    name = x509.Name([x509.NameAttribute(x509.NameOID.COMMON_NAME, "127.0.0.1")])
    certificate = (
        x509.CertificateBuilder()
        .subject_name(name)
        .issuer_name(name)
        .public_key(key.public_key())
        .serial_number(x509.random_serial_number())
        .not_valid_before(now - timedelta(minutes=1))
        .not_valid_after(now + timedelta(days=1))
        .add_extension(x509.SubjectAlternativeName([x509.IPAddress(ip_address("127.0.0.1"))]), False)
        .sign(key, hashes.SHA256())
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


def capture(binary: Path, address: str, output: Path, profile: Path | None = None) -> tuple[int, int, int]:
    command = [binary]
    if profile is not None:
        command += ["--profile", profile]
    subprocess.run([*command, "--capture", output, address], cwd=binary.parent, check=True, timeout=60)
    with Image.open(output) as image:
        rgb = image.convert("RGB")
        return rgb.getpixel((rgb.width // 2, rgb.height // 2))


def test_untrusted_tls(binary: Path, handler, output: Path) -> None:
    with UntrustedTlsServer(handler, untrusted_context(output)) as server:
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


def visited_pages(profile: Path) -> set[str]:
    try:
        library = (profile / "library.json").read_text(encoding="utf-8")
    except FileNotFoundError:
        return set()
    return {page["url"] for page in json.loads(library)["history"]}


def test_profile_recovery(binary: Path, address: str, output: Path) -> None:
    profile = output / "profile"
    first = f"{address}?before-termination"
    second = f"{address}?after-termination"
    process = subprocess.Popen([binary, "--profile", profile, first], cwd=binary.parent)
    try:
        deadline = time.monotonic() + 45
        while first not in visited_pages(profile):
            if process.poll() is not None:
                raise SystemExit("SaoLa exited before writing the saved visit")
            if time.monotonic() >= deadline:
                raise SystemExit("Timed out waiting for SaoLa to save the visit")
            time.sleep(0.05)
    finally:
        if process.poll() is None:
            process.kill()
        process.wait(timeout=15)

    rendered = capture(binary, second, output / "profile-recovered.png", profile=profile)
    if rendered != (35, 123, 72) or not {first, second} <= visited_pages(profile):
        raise SystemExit("SaoLa did not recover the saved profile after process termination")
    print("SaoLa reopened the saved profile after abrupt process termination")


def test_attachment_navigation(binary: Path, output: Path) -> None:
    with http.server.ThreadingHTTPServer(("127.0.0.1", 0), AttachmentFixture) as server:
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            origin = f"http://127.0.0.1:{server.server_port}"
            inline = capture(binary, f"{origin}/inline", output / "inline.png")
            if inline != (60, 90, 120):
                raise SystemExit(f"The inline attachment control did not render: {inline}")

            for route in ("attachment", "redirect", "duplicate"):
                path = output / f"blocked-{route}.png"
                result = subprocess.run(
                    [binary, "--capture", path, f"{origin}/{route}"],
                    cwd=binary.parent, capture_output=True, text=True, timeout=60,
                )
                if (result.returncode == 0 or path.exists()
                        or "Navigation stopped before a page could be captured." not in result.stderr):
                    raise SystemExit(f"The browser did not stop the {route} navigation")

            frame_blank = capture(binary, f"{origin}/frame-blank", output / "frame-blank.png")
            frame_inline = capture(binary, f"{origin}/frame-inline", output / "frame-inline.png")
            if frame_blank == inline or frame_inline != inline:
                raise SystemExit("The inline iframe control did not render")
            for route in ("frame-attachment", "frame-cross-attachment"):
                rendered = capture(binary, f"{origin}/{route}", output / f"{route}.png")
                if rendered != frame_blank:
                    raise SystemExit(f"The {route} iframe differed from the blank control")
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
    parser.add_argument("--profile-recovery", action="store_true", help="Reopen a test profile after terminating its browser process")
    parser.add_argument("--attachments", action="store_true", help="Check that attachments cannot become documents")
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    handler = functools.partial(http.server.SimpleHTTPRequestHandler, directory=FIXTURE)

    with tempfile.TemporaryDirectory(prefix="saola-smoke-") as scratch:
        output = Path(scratch)
        blank = capture(binary, "about:blank", output / "blank.png")
        if blank != (255, 255, 255):
            raise SystemExit(f"Unexpected pixel from about:blank: {blank}")

        with http.server.ThreadingHTTPServer(("127.0.0.1", 0), handler) as server:
            thread = threading.Thread(target=server.serve_forever, daemon=True)
            thread.start()
            try:
                address = f"http://127.0.0.1:{server.server_port}/index.html"
                rendered = capture(binary, address, output / "fixture.png")
                if args.profile_recovery:
                    test_profile_recovery(binary, address, output)
            finally:
                server.shutdown()
                thread.join()

        if rendered != (35, 123, 72):
            raise SystemExit(f"Unexpected pixel from the JavaScript fixture: {rendered}")
        if args.tls:
            test_untrusted_tls(binary, handler, output)
        if args.attachments:
            test_attachment_navigation(binary, output)
    print("SaoLa rendered about:blank and the loopback JavaScript fixture")


if __name__ == "__main__":
    main()
