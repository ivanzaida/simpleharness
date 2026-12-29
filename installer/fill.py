import sys

with open(sys.argv[1], "wb", buffering=0) as file:
    for size in (1 << 20, 1 << 12, 1 << 9):
        try:
            while file.write(b"\0" * size) == size:
                pass
        except OSError:
            pass
