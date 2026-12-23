"""Says where the threads of a program stand, for one that does not go on: python scripts/stacks.py <process number>

It needs no debugger. Windows' own `dbghelp` reads the names from the `.pdb` beside the program.
"""

import ctypes
import re
import sys
from ctypes import wintypes
from pathlib import Path

# Threads that wait for work. They are left out, as all others in a program that is stuck are of interest.
IDLE = re.compile(r"NtWaitForWorkViaWorkerFactory|run_tests_console|images::decoded::worker|park::Inner::park|blocking::pool::Inner::run|tokio::runtime::.*::park")
# What the language puts between the functions that somebody has written.
DULL = re.compile(r"^(core::ops::function|std::panick|std::panic|core::panic|alloc::boxed|std::sys::|std::rt|__rust|Rtl|BaseThread|std::thread::lifecycle|tokio::runtime::task)|catch_unwind|AssertUnwindSafe|short_backtrace|spawn_unchecked")
MOST_FRAMES = 30


class Address(ctypes.Structure):
    _fields_ = [("offset", ctypes.c_uint64), ("segment", wintypes.WORD), ("mode", ctypes.c_int)]


class Frame(ctypes.Structure):  # STACKFRAME64
    _fields_ = [
        *((name, Address) for name in ("pc", "back", "frame", "stack", "store")),
        ("entry", ctypes.c_void_p),
        ("parameters", ctypes.c_uint64 * 4),
        ("flags", wintypes.BOOL * 2),
        ("kept", ctypes.c_uint64 * 3),
        ("helper", ctypes.c_byte * 112),
    ]


class Symbol(ctypes.Structure):  # SYMBOL_INFO
    _fields_ = [
        ("size_of_this", wintypes.ULONG),
        ("before", ctypes.c_byte * 76),
        ("most", wintypes.ULONG),
        ("name", ctypes.c_char * 2048),
    ]


class Line(ctypes.Structure):  # IMAGEHLP_LINE64
    _fields_ = [
        ("size_of_this", wintypes.DWORD),
        ("key", ctypes.c_void_p),
        ("number", wintypes.DWORD),
        ("file", ctypes.c_char_p),
        ("address", ctypes.c_uint64),
    ]


class Program(ctypes.Structure):  # PROCESSENTRY32W
    _fields_ = [
        ("size_of_this", wintypes.DWORD),
        ("usage", wintypes.DWORD),
        ("process", wintypes.DWORD),
        ("heap", ctypes.c_size_t),
        *((name, wintypes.DWORD) for name in ("module", "threads", "parent", "priority", "flags")),
        ("name", wintypes.WCHAR * 260),
    ]


class Entry(ctypes.Structure):  # THREADENTRY32
    _fields_ = [(name, wintypes.DWORD) for name in ("size_of_this", "usage", "thread", "process", "priority", "delta", "flags")]


def plain(name):
    """`_ZN4lurq2ui5input9InputView7padding17h0123456789abcdefE` as `lurq::ui::input::InputView::padding`."""
    found = re.match(r"_?ZN(.*)E$", name)
    if not found:
        return name
    rest, parts = found[1], []
    while number := re.match(r"\d+", rest):
        ends = number.end() + int(number[0])
        parts.append(rest[number.end() : ends])
        rest = rest[ends:]
    name = "::".join(part for part in parts if not re.fullmatch(r"h[0-9a-f]{16}", part)).replace("..", "::")
    for mark, sign in {"LT": "<", "GT": ">", "RF": "&", "LP": "(", "RP": ")", "C": ",", "BP": "*"}.items():
        name = name.replace(f"${mark}$", sign)
    return re.sub(r"\$u([0-9a-f]+)\$", lambda code: chr(int(code[1], 16)), name)


def below(number):
    """The programs that this one has started, and those that they have: the number and the name of each."""
    kernel = ctypes.WinDLL("kernel32")
    kernel.CreateToolhelp32Snapshot.restype = wintypes.HANDLE
    listed, entry = wintypes.HANDLE(kernel.CreateToolhelp32Snapshot(2, 0)), Program(size_of_this=ctypes.sizeof(Program))
    all_of_them, more = [], kernel.Process32FirstW(listed, ctypes.byref(entry))
    while more:
        all_of_them.append((entry.process, entry.parent, entry.name))
        more = kernel.Process32NextW(listed, ctypes.byref(entry))
    kernel.CloseHandle(listed)
    found = [(number, "")]
    for parent, _ in found:
        found += [(process, name) for process, above, name in all_of_them if above == parent and process != parent]
    return found[1:]


def stacks(number):
    """Gives a text for each thread of this process that is not idle, the innermost function first."""
    kernel, helper = ctypes.WinDLL("kernel32", use_last_error=True), ctypes.WinDLL("dbghelp", use_last_error=True)
    handle, pointer, wide = wintypes.HANDLE, ctypes.c_void_p, ctypes.c_uint64
    for call in (kernel.OpenProcess, kernel.OpenThread, kernel.CreateToolhelp32Snapshot):
        call.restype = handle
    kernel.GetThreadContext.argtypes = [handle, pointer]
    kernel.QueryFullProcessImageNameW.argtypes = [handle, wintypes.DWORD, wintypes.LPWSTR, pointer]
    helper.StackWalk64.argtypes = [wintypes.DWORD, handle, handle, *[pointer] * 6]
    helper.SymInitialize.argtypes = [handle, ctypes.c_char_p, wintypes.BOOL]
    for call in (helper.SymFromAddr, helper.SymGetLineFromAddr64):
        call.argtypes = [handle, wide, pointer, pointer]

    process = handle(kernel.OpenProcess(0x1FFFFF, False, number))
    path = ctypes.create_unicode_buffer(1024)
    if not process or not kernel.QueryFullProcessImageNameW(process, 0, path, ctypes.byref(wintypes.DWORD(1024))):
        raise ctypes.WinError(ctypes.get_last_error())
    helper.SymSetOptions(0x16)  # names as they were written, with their lines, read once they are needed
    helper.SymInitialize(process, str(Path(path.value).parent).encode(), True)
    tables, base = (ctypes.cast(call, pointer) for call in (helper.SymFunctionTableAccess64, helper.SymGetModuleBase64))

    def where(address):
        symbol, line = Symbol(size_of_this=88, most=2000), Line(size_of_this=ctypes.sizeof(Line))
        by = ctypes.c_uint64()
        name = plain(symbol.name.decode(errors="replace")) if helper.SymFromAddr(process, address, ctypes.byref(by), ctypes.byref(symbol)) else hex(address)
        if not helper.SymGetLineFromAddr64(process, address, ctypes.byref(by), ctypes.byref(line)):
            return name[:160]
        return f"{name[:160]}  {'/'.join(Path(line.file.decode(errors='replace')).parts[-3:])}:{line.number}"

    def frames(thread):
        room = ctypes.create_string_buffer(1232 + 16)
        context = ctypes.addressof(room) + 15 & ~15  # it has to begin at a multiple of 16
        at = lambda offset, kind=ctypes.c_uint64: kind.from_address(context + offset)
        at(0x30, ctypes.c_uint32).value = 0x10001F
        kernel.GetThreadContext(thread, context)
        frame = Frame()
        for part, offset in ((frame.pc, 0xF8), (frame.stack, 0x98), (frame.frame, 0xA0)):
            part.offset, part.mode = at(offset).value, 3
        while helper.StackWalk64(0x8664, process, thread, ctypes.byref(frame), context, None, tables, base, None) and frame.pc.offset:
            yield where(frame.pc.offset)

    listed, entry = handle(kernel.CreateToolhelp32Snapshot(4, 0)), Entry(size_of_this=ctypes.sizeof(Entry))
    more = kernel.Thread32First(listed, ctypes.byref(entry))
    while more:
        if entry.process == number:
            thread = handle(kernel.OpenThread(0x1FFFFF, False, entry.thread))
            kernel.SuspendThread(thread)
            try:
                stand = list(frames(thread))
            finally:
                kernel.ResumeThread(thread)
                kernel.CloseHandle(thread)
            if not any(IDLE.search(frame) for frame in stand):
                telling = [frame for frame in stand if not DULL.search(frame)]
                cut = [f"... {len(telling) - MOST_FRAMES} more"] if len(telling) > MOST_FRAMES else []
                yield "\n".join([f"Thread {entry.thread}:", *(f"  {frame}" for frame in telling[:MOST_FRAMES] + cut)])
        more = kernel.Thread32Next(listed, ctypes.byref(entry))
    helper.SymCleanup(process)
    kernel.CloseHandle(process)
    kernel.CloseHandle(listed)


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    print("\n\n".join(stacks(int(sys.argv[1]))))
