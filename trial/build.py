"""Builds the relay and the program for this computer. `linux` packs the relay for Portainer instead."""

import subprocess
import sys
from pathlib import Path

TRIAL = Path(__file__).resolve().parent


def run(*command):
    subprocess.run([str(part) for part in command], cwd=TRIAL, check=True)


if "linux" in sys.argv:
    run("cargo", "build", "--release", "--target", "x86_64-unknown-linux-musl", "-p", "relay")
    run(sys.executable, "relay/pack.py")
else:
    run("cargo", "build", "--release", "-p", "relay", "-p", "remote")
