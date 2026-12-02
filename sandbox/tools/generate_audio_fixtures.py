"""Generate original PCM fixtures. With --vlc, encode the stereo tone as Ogg Vorbis."""
import argparse
import math
import struct
import subprocess
import tempfile
import wave
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
RATE = 48_000


def save(path, values):
    with wave.open(str(path), "wb") as writer:
        writer.setnchannels(2)
        writer.setsampwidth(2)
        writer.setframerate(RATE)
        writer.writeframes(b"".join(struct.pack("<hh", *pair) for pair in values))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--vlc", type=Path)
    options = parser.parse_args()
    output = ROOT / "sandbox/assets/audio"
    output.mkdir(parents=True, exist_ok=True)
    count = RATE // 5
    values = []
    for i in range(count):
        envelope = min(1, i / 320, (count - 1 - i) / 2300)
        left = math.sin(math.tau * 510 * i / RATE)
        right = math.sin(math.tau * 710 * i / RATE)
        values.append((round(1600 * envelope * left), round(900 * envelope * right)))
    wave_path = output / "chime.wav"
    save(wave_path, values)
    if options.vlc:
        # Encode with the installed VLC's Vorbis plugin. This fixture is
        # independently authored PCM, with no external source recording.
        with tempfile.TemporaryDirectory() as temporary:
            destination = Path(temporary) / "encoded.ogg"
            stream = f"#transcode{{acodec=vorb,ab=96,channels=2}}:std{{access=file,mux=ogg,dst='{destination.as_posix()}'}}"
            subprocess.run([str(options.vlc), "--intf", "dummy", "--no-one-instance",
                            "--ignore-config", "--no-video", "--sout", stream,
                            str(wave_path), "vlc://quit"], check=True, timeout=20,
                           creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
            data = destination.read_bytes()
            if not data.startswith(b"OggS") or b"\x01vorbis" not in data:
                raise RuntimeError("VLC did not encode Vorbis")
            (output / "chime.ogg").write_bytes(data)


if __name__ == "__main__":
    main()
