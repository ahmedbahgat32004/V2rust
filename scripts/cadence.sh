#!/bin/sh
# One published cut a day, or one per theme, whichever is fewer.
#
# 28 cuts landed between 1.191 and 1.218 in three days, and a person cannot work
# out which of them matters. The tag-on-green rule stays; this is about pace. The
# check asks GitHub for the newest release and refuses a second one on the same
# UTC day unless the workflow was told why (V2R_CADENCE_OVERRIDE, set only by the
# release input, and only for a cut that fixes something he can see).
#
# Runs without network access? Then it says so and passes: a cadence check that
# cannot read the date must not be the reason a release is blocked.
set -u
if [ -n "${V2R_CADENCE_OVERRIDE:-}" ]; then
    echo "cadence: overridden for this cut - $V2R_CADENCE_OVERRIDE"
    exit 0
fi
latest=$(gh release list --limit 1 --json publishedAt --jq '.[0].publishedAt' 2>/dev/null) || latest=""
if [ -z "$latest" ] || [ "$latest" = "null" ]; then
    echo "cadence: no published release could be read, so the pace cannot be judged here."
    exit 0
fi
last_day=${latest%%T*}
today=$(date -u +%Y-%m-%d)
if [ "$last_day" = "$today" ]; then
    echo "cadence: a cut was published today ($latest). One cut a day: this one rides tomorrow, or the workflow is given a reason it fixes something he can see." >&2
    exit 1
fi
echo "cadence: the last cut was $last_day, so today is clear."
exit 0
