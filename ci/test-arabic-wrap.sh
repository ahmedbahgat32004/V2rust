#!/usr/bin/env bash
# A wrapped Arabic string has to be broken before it is shaped. `label()` shapes the whole
# string and lets the layout break the result, so the paragraph's opening words land on its
# last line - the card reads "… ويتحقق من التحديثات." then "يبقى تطبيق", a sentence that looks
# cut. `paragraph()` breaks the logical text first and shapes each line.
#
# Nothing about that is visible to a type check or a unit test of the shaping, so this reads
# the source: a string long enough to wrap on a phone must not be drawn through `label()`.
# The numbers are the width of the container, not a style choice - at the sizes this app uses,
# an Arabic label of 25 characters is about 190 px, and a card inside the 411 dp screen gives
# about 370 px. Buttons are wider and their labels are short, so they get their own limit.
set -euo pipefail
root=$(cd -- "$(dirname -- "$0")/.." && pwd)
python3 - "$root" <<'PY'
import re, sys, pathlib

root = pathlib.Path(sys.argv[1])
arabic = re.compile(r'[\u0600-\u06FF]')
label_limit = 25
button_limit = 40
problems = []

for path in sorted(root.glob('phase2/src/*.rs')):
    lines = path.read_text(encoding='utf-8').split('\n')
    for index, line in enumerate(lines):
        for kind, limit in (('ui.label(label(', label_limit), ('Button::new(label(', button_limit)):
            if kind not in line:
                continue
            blob = ' '.join(lines[index:index + 4])
            texts = re.findall(r'"((?:[^"\\]|\\.)*)"', blob)
            literal = next((t for t in texts if arabic.search(t)), '')
            if len(literal) >= limit:
                problems.append(
                    f"{path.relative_to(root)}:{index + 1}: {len(literal)} characters drawn through "
                    f"{kind}... — use paragraph() so the wrap happens before the shaping: {literal[:50]!r}"
                )

if problems:
    print("Arabic drawn through label() at a length that wraps:")
    for problem in problems:
        print("  " + problem)
    sys.exit(1)
print(f"PASS: no Arabic string long enough to wrap is drawn through label() "
      f"(labels under {label_limit} characters, buttons under {button_limit})")
PY
