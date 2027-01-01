"""Builds the relay for Linux and packs it with its Dockerfile, for "Upload" on the page "Build image" of Portainer."""

import io
import subprocess
import tarfile
from pathlib import Path

OWN = Path(__file__).resolve().parent
ROOT = OWN.parents[1]
LINUX = "x86_64-unknown-linux-musl"
PACKED = ROOT / "target/shrelay.tar"

subprocess.run(["cargo", "build", "--release", "--target", LINUX, "--package", "simpleharness-relay"], cwd=ROOT, check=True)
with tarfile.open(PACKED, "w") as tar:
    for name, source, mode in [("Dockerfile", OWN / "Dockerfile", 0o644), ("relay", ROOT / f"target/{LINUX}/release/simpleharness-relay", 0o755)]:
        content = source.read_bytes()
        entry = tarfile.TarInfo(name)
        entry.size, entry.mode = len(content), mode
        tar.addfile(entry, io.BytesIO(content))
    folder = tarfile.TarInfo("data")
    folder.type, folder.mode = tarfile.DIRTYPE, 0o755
    tar.addfile(folder)
print(PACKED, PACKED.stat().st_size)
