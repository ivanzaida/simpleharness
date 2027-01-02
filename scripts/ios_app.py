"""Builds simpleharness for the iPhone and tries it in the simulator, on a Mac with Xcode.

  python3 scripts/ios_app.py                    builds target/ios/simpleharness.app for the simulator
  python3 scripts/ios_app.py run                does the same, installs it in the simulator that is on, and opens it

It is a debug build and signed by nobody, so it runs in no iPhone.
"""

import os
import plistlib
import re
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PACKAGE = "simpleharness-ios"
TARGET = "aarch64-apple-ios-sim"
APP = ROOT / "target/ios/simpleharness.app"
IDENTIFIER = "dev.lurq.simpleharness.ios"
OLDEST = "17.0"
ICON = ROOT / "designs/icon/mac/1024.png"
# The name in Info.plist, and the side of the picture that the system looks for by it.
ICONS = {"AppIcon60x60@2x": 120, "AppIcon60x60@3x": 180}


def tool(*command):
    done = subprocess.run([*map(os.fspath, command)], capture_output=True, text=True)
    if done.returncode:
        sys.exit(f"{command[0]} has failed:\n{done.stdout}{done.stderr}")
    return done.stdout


def compile_program():
    command = ["cargo", "build", "--locked", "--package", PACKAGE, "--target", TARGET]
    if subprocess.run(command, cwd=ROOT).returncode:
        sys.exit("It cannot be built; see above.")
    return ROOT / "target" / TARGET / "debug" / PACKAGE


def about():
    version = re.search(r'^version = "(.+?)"$', (ROOT / "Cargo.toml").read_text(encoding="utf-8"), re.MULTILINE)[1]
    return {
        "CADisableMinimumFrameDurationOnPhone": True,
        "CFBundleDevelopmentRegion": "en",
        "CFBundleDisplayName": "simpleharness",
        "CFBundleExecutable": PACKAGE,
        "CFBundleIcons": {"CFBundlePrimaryIcon": {"CFBundleIconFiles": ["AppIcon60x60"]}},
        "CFBundleIdentifier": IDENTIFIER,
        "CFBundleInfoDictionaryVersion": "6.0",
        "CFBundleName": "simpleharness",
        "CFBundlePackageType": "APPL",
        "CFBundleShortVersionString": version,
        "CFBundleSupportedPlatforms": ["iPhoneSimulator"],
        "CFBundleVersion": version,
        "LSRequiresIPhoneOS": True,
        "MinimumOSVersion": OLDEST,
        # Without one of them iOS ends the app as soon as it asks.
        "NSCameraUsageDescription": "To scan the code of a computer, and to take a picture for an agent.",
        "NSFaceIDUsageDescription": "To know that it is you who allows an agent something.",
        "NSPhotoLibraryUsageDescription": "To send pictures to an agent.",
        "UIApplicationSceneManifest": {
            "UIApplicationSupportsMultipleScenes": False,
            "UISceneConfigurations": {
                "UIWindowSceneSessionRoleApplication": [
                    {"UISceneConfigurationName": "Default", "UISceneDelegateClassName": "LurqSceneDelegate"}
                ]
            },
        },
        "UIDeviceFamily": [1],
        "UILaunchScreen": {},
        "UISupportedInterfaceOrientations": ["UIInterfaceOrientationPortrait"],
    }


def put_together(program):
    shutil.rmtree(APP, ignore_errors=True)
    APP.mkdir(parents=True)
    shutil.copy2(program, APP / PACKAGE)
    (APP / "Info.plist").write_bytes(plistlib.dumps(about()))
    for name, side in ICONS.items():
        tool("sips", "-z", str(side), str(side), ICON, "--out", APP / f"{name}.png")
    # Without a name: the simulator of a Mac with Apple silicon starts nothing that has no signature at all.
    tool("codesign", "--force", "--sign", "-", APP)
    print(f"Built {APP.relative_to(ROOT)}")


def run():
    tool("xcrun", "simctl", "install", "booted", APP)
    print(tool("xcrun", "simctl", "launch", "--terminate-running-process", "booted", IDENTIFIER).strip())


if __name__ == "__main__":
    if sys.platform != "darwin" or sys.argv[1:] not in ([], ["run"]):
        sys.exit(__doc__)
    put_together(compile_program())
    if sys.argv[1:]:
        run()
