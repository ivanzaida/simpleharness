"""Tries the installer against the real Windows Installer. It installs and removes simpleharness, so it runs only on GitHub.

  python installer/test_package.py make <folder>    builds small packages of programs that only stand in for ours
  python installer/test_package.py real <folder>    puts the package that build.py has made there instead
  python installer/test_package.py run <folder> <class>    tries what is there
"""
import ctypes
import os
import re
import shutil
import subprocess
import sys
import threading
import time
import unittest
import winreg
from ctypes import wintypes
from pathlib import Path

import build

CSC = Path(os.environ["SystemRoot"]) / "Microsoft.NET/Framework64/v4.0.30319/csc.exe"
MSIEXEC = Path(os.environ["SystemRoot"]) / "System32/msiexec.exe"
LOCAL = Path(os.environ["LOCALAPPDATA"])
USUAL = LOCAL / "Programs/simpleharness"
OURS = LOCAL / "simpleharness"
KEPT = LOCAL / "simpleharness-tests"
MENU = Path(os.environ["APPDATA"]) / "Microsoft/Windows/Start Menu/Programs/simpleharness.lnk"
BUILDS = {"old": "1.0.0", "new": "2.0.0", "again": "2.0.0"}
PROGRAMS = [name for name in build.NAMES if name.endswith(".exe")]
REMOTE = "simpleharness-remote.exe"  # it has no window that could be closed, so the installer ends it
RUN = r"Software\Microsoft\Windows\CurrentVersion\Run"
FAILED = 1603
INSTALLED = 5  # INSTALLSTATE_DEFAULT
IN_SCRIPT, NO_WAIT, PROGRAM_IN_FOLDER, ERROR = 0x400, 0xC0, 34, 19
FOLDER = Path()
msi = ctypes.WinDLL("msi")
user32 = ctypes.WinDLL("user32")
user32.GetDlgItem.restype = wintypes.HWND
user32.GetDlgItem.argtypes = [wintypes.HWND, ctypes.c_int]
user32.PostMessageW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]
CANCELLED = 1602
WM_CLOSE, WM_COMMAND, BM_CLICK, IDCANCEL, IDYES = 0x10, 0x111, 0xF5, 2, 6


def asked(done):
    if done:
        raise OSError(f"Windows Installer says {done}")


def in_database(package, *orders, read=False):
    database, view, row = wintypes.ULONG(), wintypes.ULONG(), wintypes.ULONG()
    asked(msi.MsiOpenDatabaseW(str(package), ctypes.c_void_p(0 if read else 1), ctypes.byref(database)))
    try:
        for order in orders:
            asked(msi.MsiDatabaseOpenViewW(database, order, ctypes.byref(view)))
            asked(msi.MsiViewExecute(view, 0))
            if read:
                asked(msi.MsiViewFetch(view, ctypes.byref(row)))
                text, units = ctypes.create_unicode_buffer(1024), wintypes.DWORD(1024)
                asked(msi.MsiRecordGetStringW(row, 1, text, ctypes.byref(units)))
                msi.MsiCloseHandle(row)
            msi.MsiCloseHandle(view)
        if not read:
            asked(msi.MsiDatabaseCommit(database))
        return text.value if read else None
    finally:
        msi.MsiCloseHandle(database)


def product(package):
    return in_database(package, "SELECT `Value` FROM `Property` WHERE `Property` = 'ProductCode'", read=True)


def make(folder):
    for name, version in BUILDS.items():
        files = folder / name
        files.mkdir(parents=True)
        for program in PROGRAMS:
            source = folder / "build.cs"
            source.write_text(f'static partial class StandIn {{ public const string Version = "{version}"; const string Build = "{name} {program}"; }}', encoding="utf-8")
            build.run(CSC, "/nologo", "/target:winexe", "/platform:x64", f"/out:{files / program}", build.HERE / "standin.cs", source)
        for other in build.OTHERS:
            (files / other).write_text(f"{name} {other}", encoding="utf-8")
        (files / "simpleharness.png").write_bytes(name.encode() + os.urandom(8 << 20))
        build.package(files, version, folder / f"{name}.msi")


def real(folder):
    made = build.ROOT / "target/installer"
    shutil.copytree(made / "files", folder / "real")
    (package,) = made.glob("*.msi")
    shutil.copy2(package, folder / "real.msi")


def known():
    return [package.stem for package in sorted(FOLDER.glob("*.msi")) if msi.MsiQueryProductStateW(product(package)) == INSTALLED]


def listed():
    found = []
    for root, view in ((winreg.HKEY_CURRENT_USER, 0), (winreg.HKEY_LOCAL_MACHINE, winreg.KEY_WOW64_64KEY), (winreg.HKEY_LOCAL_MACHINE, winreg.KEY_WOW64_32KEY)):
        try:
            key = winreg.OpenKey(root, r"Software\Microsoft\Windows\CurrentVersion\Uninstall", 0, winreg.KEY_READ | view)
        except FileNotFoundError:
            continue
        for at in range(winreg.QueryInfoKey(key)[0]):
            with winreg.OpenKey(key, winreg.EnumKey(key, at)) as app:
                try:
                    if winreg.QueryValueEx(app, "DisplayName")[0] != "simpleharness":
                        continue
                    version = winreg.QueryValueEx(app, "DisplayVersion")[0]
                except FileNotFoundError:
                    continue
                try:
                    is_hidden = winreg.QueryValueEx(app, "SystemComponent")[0] == 1
                except FileNotFoundError:
                    is_hidden = False
                if not is_hidden:
                    found.append(version)
    return found


def for_next_start():
    try:
        with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Control\Session Manager") as key:
            return [each for each in winreg.QueryValueEx(key, "PendingFileRenameOperations")[0] if "simpleharness" in each]
    except FileNotFoundError:
        return []


def leads_to():
    if not MENU.exists():
        return None
    asks = f"[Console]::OutputEncoding = [Text.Encoding]::UTF8; (New-Object -ComObject WScript.Shell).CreateShortcut('{MENU}').TargetPath"
    return Path(build.run("powershell", "-NoProfile", "-NonInteractive", "-Command", asks).strip())


def content(folder):
    return {str(file.relative_to(folder)): file.read_bytes() for file in folder.rglob("*") if file.is_file()} if folder.exists() else {}


class Package(unittest.TestCase):
    def setUp(self):
        self.addCleanup(self.remains_of_all)
        self.logs = 0
        self.log = ""
        self.begin()

    def begin(self):
        self.remains_of_all()
        KEPT.mkdir()

    def remains_of_all(self):
        if KEPT.exists():
            (KEPT / "stop").touch()
            time.sleep(0.5)
        for package in FOLDER.glob("*.msi"):
            self.windows_installer(f'/x {product(package)} /quiet')
        for folder in (KEPT, OURS, LOCAL / "variant"):
            shutil.rmtree(folder, ignore_errors=True)

    def windows_installer(self, words, log=None):
        more = f' /norestart /l*v "{log}"' if log else ""
        with subprocess.Popen(f'"{MSIEXEC}" {words}{more}') as running:
            self.running = running
            try:
                return running.wait(60)
            except subprocess.TimeoutExpired:
                running.kill()
                raise

    def order(self, words, wants=0):
        self.logs += 1
        log = KEPT / f"größe {self.logs}.log"
        code = self.windows_installer(words, log)
        self.log = log.read_text(encoding="utf-16", errors="replace")
        self.assertEqual(code, wants, self.told())

    def told(self):
        telling = r"Return value 3|Error \d{4}|actual error|-- |in use|[Rr]eboot|Note: 1: (1[3-9]|2[3-9])\d\d|Command Line|Rollback:"
        return "\n".join(line[:300] for line in self.log.splitlines() if re.search(telling, line) and not re.search("Property.S.|Note: 1: (1401|1402|2205|2228|2318|2727|2898)", line))[-6000:]

    def assert_told(self, sentence):
        self.assertTrue(sentence in self.log, f"it does not say {sentence!r}:\n{self.told()}")

    def install(self, package, folder=None, ui="/quiet", wants=0, more=""):
        package = package if isinstance(package, Path) else FOLDER / f"{package}.msi"
        self.order(f'/i "{package}" {ui}' + (f' INSTALLFOLDER="{folder}"' if folder else "") + more, wants)

    def remove(self, build_name, ui="/quiet", wants=0):
        self.order(f'/x {product(FOLDER / f"{build_name}.msi")} {ui}', wants)

    def variant(self, name, *steps, when="NOT REMOVE"):
        package = LOCAL / "variant" / f"{name}.msi"
        package.parent.mkdir(exist_ok=True)
        shutil.copyfile(FOLDER / f"{name}.msi", package)
        for step, kind, folder, command_or_sentence, place in steps:
            if isinstance(place, str):
                place = in_database(package, f"SELECT `Sequence` FROM `InstallExecuteSequence` WHERE `Action` = '{place}'", read=True)
            in_database(package, f"INSERT INTO `CustomAction` (`Action`, `Type`, `Source`, `Target`) VALUES ('{step}', {kind}, '{folder}', '{command_or_sentence}')",
                        f"INSERT INTO `InstallExecuteSequence` (`Action`, `Condition`, `Sequence`) VALUES ('{step}', '{when}', {place})")
        return package

    def assert_whole(self, name, folder=USUAL, is_known=True):
        there, wanted = content(folder), content(FOLDER / name)
        self.assertEqual(sorted(there), sorted(build.NAMES))
        self.assertEqual([file for file in wanted if there[file] != wanted[file]], [], f"these are not of {name}")
        self.assertEqual(listed(), [BUILDS.get(name) or build.release.version(FOLDER)])
        self.assertEqual(known(), [name] if is_known else [], self.told())
        self.assertEqual(leads_to(), folder / "simpleharness.exe")
        self.assertEqual([each for each in for_next_start() if each.lower().endswith((".exe", ".png", ".txt", "license"))], [])

    def assert_gone(self, folder=USUAL):
        self.assertFalse(folder.exists(), content(folder).keys())
        self.assertEqual(listed(), [], self.told())
        self.assertFalse(MENU.exists())
        self.assertEqual(known(), [], self.told())

    def opened(self, wait):
        for _ in range(wait * 10):
            if (KEPT / "opened").exists():
                time.sleep(0.5)
                said = (KEPT / "opened").read_text(encoding="utf-8")
                (KEPT / "opened").unlink()
                return said
            time.sleep(0.1)
        return None

    def work(self, folder, program):
        for name in ("stop", "works", "ended by itself"):
            (KEPT / name).unlink(missing_ok=True)
        running = subprocess.Popen([folder / program, "work"])
        self.until_it_works()
        return running

    def until_it_works(self):
        for _ in range(100):
            if (KEPT / "works").exists():
                return
            time.sleep(0.1)
        self.fail("the program did not start")

    def let_it_end(self, running=None):
        """It says so only when it has ended by itself."""
        self.assertFalse((KEPT / "ended by itself").exists())
        (KEPT / "stop").touch()
        for _ in range(100):
            if (KEPT / "ended by itself").exists():
                if running:
                    running.wait(10)
                time.sleep(0.5)
                return
            time.sleep(0.1)
        self.fail("somebody else has ended the program")


class Installing(Package):
    def test_first_install_and_removal_leave_what_is_the_persons(self):
        self.assertFalse(ctypes.windll.shell32.IsUserAnAdmin())
        OURS.mkdir()
        (OURS / "chats.db").write_bytes(b"chats")
        build.run("cmdkey", "/generic:simpleharness/installer-test", "/user:somebody", "/pass:made-up")
        self.addCleanup(subprocess.run, ["cmdkey", "/delete:simpleharness/installer-test"], capture_output=True)
        for ui in ("/quiet", "/passive"):
            with self.subTest(ui=ui):
                self.install("old", ui=ui)
                self.assert_whole("old")
                self.assertIsNone(self.opened(3))
                self.remove("old", ui=ui)
                self.assert_gone()
                self.assertEqual(content(OURS), {"chats.db": b"chats"})
                self.assertIn("installer-test", build.run("cmdkey", "/list"))

    def test_update_stays_in_its_folder_and_opens(self):
        for ui in ("/quiet", "/passive"):
            folder = LOCAL / f"Größe der Äpfel {ui[1:]}" / "simpleharness"
            with self.subTest(ui=ui):
                self.install("old", folder, ui)
                self.assert_whole("old", folder)
                self.install("new", ui=ui)
                self.assert_whole("new", folder)
                self.assertFalse(USUAL.exists())
                self.assertEqual(self.opened(20), f"new simpleharness.exe in {folder}\\")
                self.remove("new", ui)
                self.assert_gone(folder)

    def test_data_beside_the_programs_stay_through_all_of_it(self):
        for folder in (USUAL, LOCAL / "Größe" / "simpleharness"):
            with self.subTest(folder=folder):
                self.addCleanup(shutil.rmtree, folder, ignore_errors=True)
                kept = {"simpleharness.db": b"chats", "accounts\\main\\sign-in.json": b"made up", "simpleharness.exe": b"of the person"}
                for name, what in kept.items():
                    (folder / "data" / name).parent.mkdir(parents=True, exist_ok=True)
                    (folder / "data" / name).write_bytes(what)
                self.install("old", folder)
                self.assertEqual(content(folder / "data"), kept)
                self.install("new")
                self.assertEqual(self.opened(20), f"new simpleharness.exe in {folder}\\")
                self.assertEqual(content(folder / "data"), kept)
                self.assertEqual((folder / "simpleharness.exe").read_bytes(), (FOLDER / "new/simpleharness.exe").read_bytes())
                self.remove("new")
                self.assertEqual(content(folder), {f"data\\{name}": what for name, what in kept.items()})
                self.assertEqual((listed(), known()), ([], []))
                self.install("old", folder)
                self.assertEqual(content(folder / "data"), kept)
                self.remove("old")

    def test_entry_under_the_installed_apps_removes_it(self):
        self.install("old")
        self.install("new")
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Uninstall\simpleharness") as app:
            told = {name: winreg.QueryValueEx(app, name)[0] for name in ("UninstallString", "InstallLocation", "DisplayIcon")}
        self.assertEqual(told, {"UninstallString": f"MsiExec.exe /X{product(FOLDER / 'new.msi')}", "InstallLocation": f"{USUAL}\\", "DisplayIcon": str(USUAL / "simpleharness.exe")})
        self.assertEqual(subprocess.run(told["UninstallString"] + " /quiet", timeout=300).returncode, 0)
        self.assert_gone()

    def test_removal_takes_the_start_at_the_sign_in_with_it(self):
        self.install("old")
        with winreg.CreateKey(winreg.HKEY_CURRENT_USER, RUN) as key:
            winreg.SetValueEx(key, "simpleharness-remote", 0, winreg.REG_SZ, "made up")
            self.install("new")
            self.assertEqual(winreg.QueryValueEx(key, "simpleharness-remote")[0], "made up")
            self.remove("new")
            with self.assertRaises(FileNotFoundError):
                winreg.QueryValueEx(key, "simpleharness-remote")

    def test_update_in_the_usual_folder(self):
        self.install("old")
        self.install("new")
        self.assert_whole("new")
        self.assertIsNotNone(self.opened(20))

    def test_same_package_again_mends_what_is_there(self):
        self.install("new")
        (USUAL / "simpleharness-pdf.exe").unlink()
        shutil.copyfile(FOLDER / "old/simpleharness-hands.exe", USUAL / "simpleharness-hands.exe")
        self.install("new")
        self.assert_whole("new")

    def test_other_build_of_the_same_version_takes_the_place_of_all(self):
        self.install("new")
        self.install("again")
        self.assert_whole("again")

    def test_files_that_nobody_has_installed_are_replaced(self):
        shutil.copytree(FOLDER / "again", USUAL)
        self.install("old")
        self.assert_whole("old")

    def test_older_version_is_refused(self):
        self.install("new")
        self.install("old", wants=FAILED)
        self.assert_told("A newer version of simpleharness is already installed, so 1.0.0 was not installed.")
        self.assert_whole("new")

    def test_other_folder_is_refused_and_the_same_one_is_not(self):
        folder = LOCAL / "Größe" / "simpleharness"
        self.install("old", folder)
        self.install("new", LOCAL / "other", wants=FAILED)
        self.assert_told(f"simpleharness is already installed in {folder}\\")
        self.assertFalse((LOCAL / "other").exists())
        self.assert_whole("old", folder)
        self.install("new", LOCAL / "GRÖSSE" / "simpleharness", wants=FAILED)
        self.assertFalse((LOCAL / "GRÖSSE").exists())
        self.install("new", str(folder).replace("simpleharness", "SIMPLEHARNESS"))
        self.assert_whole("new", folder)


class WhileItRuns(Package):
    def test_nothing_changes_while_a_program_runs(self):
        folder = LOCAL / "Größe" / "simpleharness"
        self.install("old", folder)
        for program in (each for each in PROGRAMS if each != REMOTE):
            running = self.work(folder, program)
            for what, order in (("update", lambda: self.install("new", wants=FAILED)), ("again", lambda: self.install("old", ui="/passive", wants=FAILED)),
                                ("remove", lambda: self.remove("old", wants=FAILED))):
                with self.subTest(program=program, what=what):
                    order()
                    self.assert_told(f"simpleharness is still running, or one of its files is in use: {program}.")
                    self.assert_whole("old", folder)
                    self.assertIsNone(running.poll())
            self.let_it_end(running)
        self.install("new")
        self.assert_whole("new", folder)

    def test_connection_to_the_relay_makes_room_unless_another_program_runs(self):
        self.install("old")
        remote = self.work(USUAL, REMOTE)
        runner = subprocess.Popen([USUAL / "simpleharness-runner.exe", "work"])
        time.sleep(1)
        self.install("new", wants=FAILED)
        self.assertIsNone(remote.poll())
        runner.kill()
        runner.wait(10)
        self.install("new")
        self.assertIsNotNone(remote.poll())
        self.assert_whole("new")

    def test_program_that_starts_after_the_look_keeps_the_old_version_whole(self):
        for program in PROGRAMS:
            with self.subTest(program=program):
                self.begin()
                self.install("old")
                late = self.variant("new", ("StartsLate", PROGRAM_IN_FOLDER | NO_WAIT, "INSTALLFOLDER", f'"[INSTALLFOLDER]{program}" work', 1410),
                                    ("Waits", PROGRAM_IN_FOLDER, "INSTALLFOLDER", "cmd.exe /c ping -n 4 127.0.0.1", 1411))
                self.install(late, wants=FAILED)
                self.until_it_works()
                self.assert_told("so everything was put back as it was" if ctypes.windll.shell32.IsUserAnAdmin() else "is being held in use")
                self.assert_whole("old")
                self.let_it_end()
                self.assertIsNone(self.opened(3))
                self.install("new")
                self.assert_whole("new")


class Cancelling(Package):
    SLOW = 'cmd.exe /c type nul > "{}" & ping -n 6 127.0.0.1'

    def slow(self, name, place, when):
        command = self.SLOW.format(KEPT / "slow")
        return self.variant(name, ("Slow", PROGRAM_IN_FOLDER | IN_SCRIPT, "INSTALLFOLDER", command, place), when=when)

    def while_it_runs(self, look, words, wants):
        @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
        def each(window, _):
            owner, kind = wintypes.DWORD(), ctypes.create_unicode_buffer(20)
            user32.GetWindowThreadProcessId(window, ctypes.byref(owner))
            user32.GetClassNameW(window, kind, 20)
            if self.running and owner.value == self.running.pid and kind.value == "#32770" and user32.IsWindowVisible(window):
                if sure := user32.GetDlgItem(window, IDYES):
                    user32.PostMessageW(sure, BM_CLICK, 0, 0)
                elif cancel := user32.GetDlgItem(window, IDCANCEL):
                    look(window, cancel)
            return True

        def watch():
            while not over.wait(0.05):
                user32.EnumWindows(each, 0)

        self.running, over = None, threading.Event()
        watching = threading.Thread(target=watch)
        watching.start()
        try:
            self.order(words, wants)
        finally:
            over.set()
            watching.join()

    def cancel_while_slow(self, words, wants):
        """It stops before the step ends, for then Windows shows the button again for some hundredths of a second."""
        looked = []

        def press(window, cancel):
            if (KEPT / "slow").exists() and time.time() - (KEPT / "slow").stat().st_mtime < 4:
                looked.append(bool(user32.IsWindowVisible(cancel)))
                if looked[-1]:
                    user32.PostMessageW(cancel, BM_CLICK, 0, 0)
                else:
                    user32.PostMessageW(window, WM_COMMAND, IDCANCEL, cancel)
                    user32.PostMessageW(window, WM_CLOSE, 0, 0)

        self.while_it_runs(press, words, wants)
        self.assertGreater(len(looked), 10)
        return any(looked)

    def test_cancel_before_the_old_version_goes_takes_all_back(self):
        self.install("old")
        package = self.slow("new", 4001, "NOT REMOVE")
        self.assertTrue(self.cancel_while_slow(f'/i "{package}" /qb', CANCELLED))
        self.assert_whole("old")
        self.assertIsNone(self.opened(3))

    def test_cancel_is_away_while_the_old_version_goes(self):
        self.install(self.slow("old", 3400, "UPGRADINGPRODUCTCODE"))
        self.assertFalse(self.cancel_while_slow(f'/i "{FOLDER / "new.msi"}" /qb', 0))
        self.assert_whole("new")
        self.remove("new")
        self.assert_gone()

    def test_cancel_is_away_in_a_removal(self):
        self.install(self.slow("old", 3400, "REMOVE"))
        self.assertFalse(self.cancel_while_slow(f'/x {product(FOLDER / "old.msi")} /qb', 0))
        self.assert_gone()


class Failing(Package):
    def test_program_that_starts_in_a_removal(self):
        self.install(self.variant("old", ("StartsLate", PROGRAM_IN_FOLDER | NO_WAIT, "INSTALLFOLDER", '"[INSTALLFOLDER]simpleharness-runner.exe" work', 1410),
                                  ("Waits", PROGRAM_IN_FOLDER, "INSTALLFOLDER", "cmd.exe /c ping -n 4 127.0.0.1", 1411), when="REMOVE"))
        self.remove("old")
        self.until_it_works()
        self.let_it_end()
        self.assertEqual((content(USUAL), listed(), known(), leads_to()), ({}, [], [], None))

    def test_failure_at_any_moment_keeps_the_old_version_whole(self):
        steps = {
            "among the files": ("Fails", PROGRAM_IN_FOLDER | IN_SCRIPT, "INSTALLFOLDER", "cmd.exe /c exit 1", 4001),
            "when all is written": ("Fails", PROGRAM_IN_FOLDER | IN_SCRIPT, "INSTALLFOLDER", "cmd.exe /c exit 1", 6299),
            "before the old one goes": ("Fails", ERROR, "", "made to fail", "RefuseRestart"),
        }
        for when, step in steps.items():
            with self.subTest(when=when):
                self.begin()
                old, new = self.variant("old", step, when="FAILS"), self.variant("new", step, when="FAILS")
                self.install(old, wants=FAILED, more=" FAILS=1")
                self.assert_gone()
                self.install(old)
                self.assert_whole("old")
                self.install(new, wants=FAILED, more=" FAILS=1")
                self.assert_whole("old")
                self.assertIsNone(self.opened(3))
                self.install(new)
                self.assert_whole("new")
                self.remove("new")
                self.assert_gone()

                self.install(old)
                self.install(new, wants=FAILED, more=" FAILS=1")
                self.remove("old")
                self.assert_gone()

    def test_version_that_cannot_be_removed_stays_whole(self):
        """Without an administrator Windows then forgets that it was installed, but not whose files these are: a later removal leaves them.
        So nothing can be tried after this, and it is the last by its name."""
        step = ("Fails", PROGRAM_IN_FOLDER | IN_SCRIPT, "INSTALLFOLDER", "cmd.exe /c exit 1", 3601)
        folder = LOCAL / "Größe" / "simpleharness"
        self.install(self.variant("old", step, when="UPGRADINGPRODUCTCODE"), folder)
        self.install("new", wants=FAILED)
        self.assert_whole("old", folder, is_known=False)
        self.assertIsNone(self.opened(3))
        self.install("new")
        self.assert_whole("new", folder)

    def test_full_disk_keeps_the_old_version_whole(self):
        disk = Path(os.environ["SMALL_DISK"])
        folder, full = disk / "Größe" / "simpleharness", disk / "Größe" / "full"
        full.parent.mkdir(exist_ok=True)
        self.addCleanup(full.unlink, missing_ok=True)
        fills = f'"{sys.executable}" "{build.HERE / "fill.py"}" "{full}"'
        while_it_writes = ("Fills", PROGRAM_IN_FOLDER | IN_SCRIPT, "TARGETDIR", fills, 3999)

        self.install(self.variant("old", while_it_writes), folder, wants=FAILED)
        self.assertTrue(full.exists(), self.told())
        full.unlink()
        self.assert_gone(folder)

        self.install("old", folder)
        self.install(self.variant("new", while_it_writes), wants=FAILED)
        self.assertTrue(full.exists(), self.told())
        self.assert_whole("old", folder)
        self.install("new", wants=FAILED)
        self.assert_whole("old", folder)
        full.unlink()
        self.install("new")
        self.assert_whole("new", folder)


class Real(Package):
    def test_real_package_installs_and_is_removed(self):
        self.install("real")
        self.assert_whole("real")
        self.remove("real")
        self.assert_gone()


def run(folder, which):
    if os.environ.get("GITHUB_ACTIONS") != "true":
        sys.exit("installer: this installs and removes simpleharness, so it runs only on GitHub")
    global FOLDER
    FOLDER = folder
    cases = unittest.defaultTestLoader.loadTestsFromTestCase({"Installing": Installing, "WhileItRuns": WhileItRuns, "Cancelling": Cancelling, "Failing": Failing, "Real": Real}[which])
    result = unittest.TextTestRunner(stream=sys.stdout, verbosity=2).run(cases)
    # The log of a run on GitHub needs a sign-in, and these lines do not.
    for case, text in [*result.failures, *result.errors]:
        text = text.strip()[-9000:].replace("%", "%25").replace("\r", "%0D").replace("\n", "%0A")
        print(f"::error title={str(case).split(' ')[0]}::{str(case).split(') ')[-1]} {text}")
    print(f"::notice title=installer::{result.testsRun} tests, {len(result.failures)} failures, {len(result.errors)} errors, {len(result.skipped)} skipped")
    sys.exit(not result.wasSuccessful())


if __name__ == "__main__":
    ways = {"make": make, "real": real, "run": run}
    if len(sys.argv) < 3 or sys.argv[1] not in ways:
        sys.exit(__doc__)
    ways[sys.argv[1]](Path(sys.argv[2]).resolve(), *sys.argv[3:])
