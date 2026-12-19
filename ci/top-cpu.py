#!/usr/bin/env python3
"""The app's CPU percentage out of a batch of Android `top` samples.

Reads the file top wrote with `-b -d 1 -n 60` and prints one percentage per line for the
process whose command line names the package, so the caller can take a median.

The column is taken from top's own header rather than by position, and the header is read
from the header line itself: Android's top prints the state letter and the CPU column as one
token ("S[%CPU]") while every data row splits them into two, so the header's index is one
short of the row it describes. Both halves of that were learned by getting them wrong: a
positional read returns a memory column, and a check against the wrong line returns nothing
at all.
"""
import re
import sys

def main() -> int:
    if len(sys.argv) != 3:
        print("usage: top-cpu.py <top output> <package>", file=sys.stderr)
        return 2
    path, package = sys.argv[1], sys.argv[2]
    with open(path, encoding="utf-8", errors="replace") as handle:
        lines = handle.read().split("\n")
    cpu = None
    for line in lines:
        tokens = line.split()
        if tokens and tokens[0] == "PID":
            for index, token in enumerate(tokens):
                if "%CPU" in token:
                    cpu = index
                    if token.strip("[]") != "%CPU":
                        cpu += 1
                    break
            break
    if cpu is None:
        print("no top header with a CPU column in the file", file=sys.stderr)
        return 1
    printed = 0
    for line in lines:
        if package not in line:
            continue
        tokens = line.split()
        if len(tokens) <= cpu:
            continue
        value = tokens[cpu].strip("[]")
        if re.fullmatch(r"[0-9]+(\.[0-9]+)?", value):
            print(value)
            printed += 1
    if printed == 0:
        print(f"no sample for {package} in {path}", file=sys.stderr)
        return 1
    return 0

if __name__ == "__main__":
    raise SystemExit(main())
