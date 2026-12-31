"""Builds simpleharness as a person uses it on a Mac, as an app of its own, and installs it.

  python3 scripts/mac_app.py                    builds and signs target/release/simpleharness.app
  python3 scripts/mac_app.py install            does the same and puts it into /Applications
  python3 scripts/mac_app.py install ~/apps     or into another folder
  python3 scripts/mac_app.py package            packs it for others as target/installer/simpleharness-<version>-<arch>.zip

Run `install` again to update. Chats, keys and settings lie elsewhere and stay as they are.
It is signed with the first "Developer ID Application" of the keychain, or without a name if there is none.

`package` needs that name. It has Apple look at the app, so that it opens on the Mac of somebody else, if the environment has a key of
App Store Connect: NOTARY_KEY is the text of its .p8 file, NOTARY_KEY_ID its number and NOTARY_ISSUER that of the team.
"""

import json
import os
import platform
import plistlib
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

import on_mac

ROOT = Path(__file__).resolve().parents[1]
RELEASE = ROOT / "target/release"
PACKAGES = ROOT / "target/installer"
NAME = "simpleharness"
APP = f"{NAME}.app"
# macOS remembers permissions and keys by it, so it never changes.
IDENTIFIER = "dev.lurq.simpleharness"
OLDEST = "14.4"
# The first is the one that opens.
PROGRAMS = (NAME, f"{NAME}-runner", f"{NAME}-pdf", f"{NAME}-hands", f"{NAME}-remote")
ICON = ROOT / "designs/icon/mac/1024.png"
SIDES = (16, 32, 128, 256, 512)
OF_THE_NOTARY = ("NOTARY_KEY", "NOTARY_KEY_ID", "NOTARY_ISSUER")


def tool(*command, **options):
    done = subprocess.run([*map(os.fspath, command)], capture_output=True, text=True, **options)
    if done.returncode:
        sys.exit(f"{command[0]} has failed, and nothing was installed:\n{done.stdout}{done.stderr}")
    return done.stdout


def compile_programs():
    print("Building. The first time takes some minutes.")
    bins = [word for program in PROGRAMS for word in ("--bin", program)]
    # What Rust strips by itself, the loader of macOS 27 refuses: "mis-aligned LINKEDIT string pool".
    env = {**os.environ, "CARGO_PROFILE_RELEASE_STRIP": "none", "MACOSX_DEPLOYMENT_TARGET": OLDEST}
    command = ["cargo", "build", "--release", "--locked", "--no-default-features", "--package", NAME, "--package", f"{NAME}-core", *bins]
    if subprocess.run(command, cwd=ROOT, env=env).returncode:
        sys.exit("It cannot be built; see above. Nothing was installed.")


def version():
    return re.search(r'^version = "(.+?)"$', (ROOT / "Cargo.toml").read_text(encoding="utf-8"), re.MULTILINE)[1]


def about():
    # An agent works with files as this app, so macOS asks in its name and shows these words.
    why = "The agents of simpleharness work with the files of your projects."
    folders = ("DesktopFolder", "DocumentsFolder", "DownloadsFolder", "NetworkVolumes", "RemovableVolumes")
    return {
        "CFBundleDevelopmentRegion": "en",
        "CFBundleDisplayName": NAME,
        "CFBundleExecutable": PROGRAMS[0],
        "CFBundleIconFile": NAME,
        "CFBundleIdentifier": IDENTIFIER,
        "CFBundleInfoDictionaryVersion": "6.0",
        "CFBundleName": NAME,
        "CFBundlePackageType": "APPL",
        "CFBundleShortVersionString": version(),
        "CFBundleURLTypes": [{"CFBundleURLName": IDENTIFIER, "CFBundleURLSchemes": [NAME], "CFBundleTypeRole": "Viewer"}],
        "CFBundleVersion": version(),
        "LSApplicationCategoryType": "public.app-category.developer-tools",
        "LSMinimumSystemVersion": OLDEST,
        # Without it the browser in the side pane opens no page of http://, but for those of this computer.
        "NSAppTransportSecurity": {"NSAllowsArbitraryLoadsInWebContent": True},
        "NSHighResolutionCapable": True,
        **{f"NS{folder}UsageDescription": why for folder in folders},
    }


def draw_icon(to):
    with tempfile.TemporaryDirectory(suffix=".iconset") as folder:
        for side in SIDES:
            for scale, end in ((1, ""), (2, "@2x")):
                pixels = str(side * scale)
                tool("sips", "--resampleHeightWidth", pixels, pixels, ICON, "--out", Path(folder) / f"icon_{side}x{side}{end}.png")
        tool("iconutil", "--convert", "icns", "--output", to, folder)


def put_together(app, programs):
    contents = app / "Contents"
    (contents / "MacOS").mkdir(parents=True)
    (contents / "Resources").mkdir()
    for program in PROGRAMS:
        place = contents / "MacOS" / program
        shutil.copy2(programs / program, place)
        tool("strip", "-S", "-x", place)
    draw_icon(contents / f"Resources/{NAME}.icns")
    shutil.copy2(ROOT / "LICENSE", contents / "Resources")
    (contents / "Info.plist").write_bytes(plistlib.dumps(about()))


def signer(identities):
    found = re.search(r'([0-9A-F]{40}) "(Developer ID Application: .+)"', identities)
    return found.groups() if found else ("-", None)


def sign(app):
    identity, name = signer(tool("security", "find-identity", "-v", "-p", "codesigning"))
    # Apple's clock is asked only for a name that others are to trust.
    stamp = "--timestamp" if name else "--timestamp=none"
    # The app last of all, for its signature covers the others. All have its name: macOS takes a notice from no other.
    for program in PROGRAMS[1:]:
        tool("codesign", "--force", "--options", "runtime", stamp, "--identifier", IDENTIFIER, "--sign", identity, app / "Contents/MacOS" / program)
    tool("codesign", "--force", "--options", "runtime", stamp, "--sign", identity, app)
    tool("codesign", "--verify", "--strict", "--deep", app)
    print(f"Signed by {name}." if name else "Signed without a name: it opens on this Mac alone, and macOS asks for permissions again after each update.")
    return name


def build():
    compile_programs()
    app = RELEASE / APP
    if app.exists():
        refuse_while_running(app)
        shutil.rmtree(app)
    put_together(app, RELEASE)
    return app, sign(app)


def refuse_while_running(app):
    # Whatever ends the runner ends the work of agents, so that is left to the person.
    running = on_mac.running_in((app / "Contents/MacOS").resolve())
    if running:
        sys.exit(f"{NAME} is still running from {app}: {', '.join(sorted(set(running)))}. Close it with everything it does, then run this again. Nothing was changed.")


def is_ours(app):
    try:
        return plistlib.loads((app / "Contents/Info.plist").read_bytes()).get("CFBundleIdentifier") == IDENTIFIER
    except (OSError, plistlib.InvalidFileException):
        return False


def install(app, folder):
    place = folder / APP
    if place.exists():
        if not is_ours(place):
            sys.exit(f"{place} is another app. Nothing was changed.")
        refuse_while_running(place)
    folder.mkdir(parents=True, exist_ok=True)
    # All of the old version or all of the new one, never some of each.
    with tempfile.TemporaryDirectory(prefix=f".{NAME}-", dir=folder) as aside:
        new, old = Path(aside) / "new.app", Path(aside) / "old.app"
        tool("ditto", app, new)
        if place.exists():
            place.rename(old)
        try:
            new.rename(place)
        except OSError:
            if old.exists():
                old.rename(place)
            raise
    print(f"Installed: {place}")


def pack(app, to):
    to.unlink(missing_ok=True)
    tool("ditto", "-c", "-k", "--keepParent", app, to)


def notary(environment):
    """What has to be told to it, or `None` if nothing is there."""
    missing = [name for name in OF_THE_NOTARY if not environment.get(name)]
    if len(missing) == len(OF_THE_NOTARY):
        return None
    if missing:
        sys.exit(f"Apple cannot look at the app: {', '.join(missing)} is missing in the environment.")
    return [environment[name] for name in OF_THE_NOTARY]


def notarize(app, key, number, issuer):
    print("Apple looks at the app. That takes some minutes.")
    with tempfile.TemporaryDirectory() as folder:
        package, file = Path(folder) / "app.zip", Path(folder) / "key.p8"
        file.touch(mode=0o600)
        file.write_text(key)
        pack(app, package)
        who = ("--key", file, "--key-id", number, "--issuer", issuer)
        # It ends well also when Apple refuses the app.
        said = json.loads(tool("xcrun", "notarytool", "submit", package, "--wait", "--timeout", "45m", "--output-format", "json", *who))
        if said.get("status") != "Accepted":
            why = tool("xcrun", "notarytool", "log", said["id"], *who)
            sys.exit(f"Apple says {said.get('status')}, and nothing was packed:\n{why}")
    # What Apple has said then lies in the app, for a Mac without a network.
    tool("xcrun", "stapler", "staple", app)
    tool("spctl", "--assess", "--type", "execute", app)


def package(app, name, environment):
    if not name:
        sys.exit("Nothing was packed: only an app that is signed by a \"Developer ID Application\" of the keychain opens for others and can update itself.")
    if told := notary(environment):
        notarize(app, *told)
    PACKAGES.mkdir(parents=True, exist_ok=True)
    to = PACKAGES / f"{NAME}-{version()}-{platform.machine()}.zip"
    pack(app, to)
    with tempfile.TemporaryDirectory() as folder:
        tool("ditto", "-x", "-k", to, folder)
        tool("codesign", "--verify", "--strict", "--deep", Path(folder) / APP)
    print(f"Packed: {to}")
    if not told:
        print(f"NOT NOTARIZED: macOS refuses to open it on another Mac after a download. For that {', '.join(OF_THE_NOTARY)} have to be in the environment.")


def main(command=None, *more):
    if command not in (None, "install", "package") or len(more) > (command == "install"):
        sys.exit(__doc__)
    if sys.platform != "darwin":
        sys.exit("This is for a Mac. On Windows it is scripts\\install.ps1.")
    if not shutil.which("cargo"):
        sys.exit("Rust is missing. Install it from https://rustup.rs and try again.")
    app, name = build()
    print(f"Built: {app}")
    if command == "install":
        install(app, Path(*more or ("/Applications",)).expanduser().resolve())
    if command == "package":
        package(app, name, os.environ)


if __name__ == "__main__":
    main(*sys.argv[1:])
