"""Regenerate the synthetic browser playback fixtures with the full GStreamer SDK."""

from pathlib import Path
import shutil
import subprocess
import tempfile


def frames(count: int = 45) -> bytes:
    # The stripe advances three grid cells (24 encoded pixels) per frame.
    video = bytearray()
    for index in range(count):
        color = (b"\xff\0\0", b"\0\xff\0", b"\0\0\xff")[index * 3 // count]
        left = 8 + (index % 45) * 3
        video.extend((color * left + b"\xff" * 24 + color * (152 - left)) * 24)
        video.extend(color * 160 * 66)
    return bytes(video)


def generate_seek_clip(work: Path, launcher: str) -> None:
    # Eight seconds of synchronized 30 fps video and 48 kHz stereo sound.
    (work / "seek.rgb").write_bytes(frames(240))
    pipeline = (
        "mp4mux name=mux faststart=true ! filesink location=seek.mp4 "
        "filesrc location=seek.rgb ! rawvideoparse format=rgb width=160 height=90 framerate=30/1 "
        "! videoscale method=0 ! videoconvert ! video/x-raw,format=I420,width=640,height=360 "
        "! x264enc tune=zerolatency speed-preset=ultrafast key-int-max=30 ! h264parse ! queue ! mux. "
        "audiotestsrc wave=sine volume=0.01 samplesperbuffer=1024 num-buffers=375 "
        "! audio/x-raw,rate=48000,channels=2 ! voaacenc bitrate=64000 ! aacparse ! queue ! mux."
    )
    subprocess.run([launcher, "-q", *pipeline.split()], cwd=work, check=True)
    shutil.copyfile(work / "seek.mp4", Path(__file__).parent / "navigation/seek.mp4")


def generate(work: Path) -> None:
    launcher = shutil.which("gst-launch-1.0")
    if not launcher:
        raise SystemExit("Put the full GStreamer SDK on PATH")
    output = Path(__file__).parent / "navigation"
    (work / "motion.rgb").write_bytes(frames())
    for name, pipeline in [
        ("colors.webm", "vp9enc deadline=1 keyframe-max-dist=15 ! webmmux"),
        ("colors.mp4", "x264enc tune=zerolatency speed-preset=ultrafast key-int-max=15 ! h264parse ! mp4mux"),
    ]:
        subprocess.run([
            launcher, "-q", "filesrc", "location=motion.rgb", "!", "rawvideoparse",
            "format=rgb", "width=160", "height=90", "framerate=24/1",
            "!", "videoscale", "method=0", "!", "videoconvert",
            "!", "video/x-raw,format=I420,width=1280,height=720",
            "!", *pipeline.split(), "!", "filesink", f"location={name}",
        ], cwd=work, check=True)
        shutil.copyfile(work / name, output / name)
    generate_seek_clip(work, launcher)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        generate(Path(directory))
