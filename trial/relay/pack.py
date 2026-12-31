"""Packs the built relay with its Dockerfile, for "Upload" on the page "Build image" of Portainer."""

import io
import tarfile
from pathlib import Path

TRIAL = Path(__file__).resolve().parent.parent
BUILT = TRIAL / "target/x86_64-unknown-linux-musl/release/relay"
PACKED = TRIAL / "target/shrelay.tar"

with tarfile.open(PACKED, "w") as tar:
    for name, source, mode in [("Dockerfile", TRIAL / "relay/Dockerfile", 0o644), ("relay", BUILT, 0o755)]:
        content = source.read_bytes()
        entry = tarfile.TarInfo(name)
        entry.size, entry.mode = len(content), mode
        tar.addfile(entry, io.BytesIO(content))
    folder = tarfile.TarInfo("data")
    folder.type, folder.mode = tarfile.DIRTYPE, 0o755
    tar.addfile(folder)
print(PACKED, PACKED.stat().st_size)
