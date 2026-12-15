#!/usr/bin/env python3
"""Fails when the UI writes a colour of its own.

Every colour the app draws has to come from a palette key, so the palette is the one
place a value is written down and the editor's list is the whole truth. A colour
constructor whose first argument is a number is a literal: it bypasses the palette
and would not follow a theme or his overrides. Constructors fed from a palette key,
such as `Color::from_rgba_unmultiplied(colour.r(), ...)` for a fade, are fine.
"""
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
SOURCE = ROOT / "phase2" / "src"

LITERAL = re.compile(
    r"\b(?:egui::)?Color(?:32)?\s*::\s*"
    r"(from_rgb|from_rgba_unmultiplied|from_rgba_premultiplied|from_gray|from_white|from_black)"
    r"\s*\(\s*(?:0x[0-9a-fA-F]+|[0-9]+)\s*[,)]"
)


def main() -> int:
    offenders = []
    files = sorted(SOURCE.glob("*.rs"))
    if not files:
        print(f"no sources under {SOURCE}", file=sys.stderr)
        return 1
    for path in files:
        for number, line in enumerate(path.read_text().splitlines(), 1):
            for match in LITERAL.finditer(line):
                offenders.append(f"{path.name}:{number}: {match.group(1)} -> {line.strip()}")
    if offenders:
        print("\n".join(offenders), file=sys.stderr)
        print(f"{len(offenders)} colour literal(s) outside the palette", file=sys.stderr)
        return 1
    print(f"no colour literals in {len(files)} source files")
    return 0


if __name__ == "__main__":
    sys.exit(main())
