#!/usr/bin/env bash
# The one place a version becomes a versionCode.
#
# major*10000 + minor*100 + patch, so 0.1.0 is 1, 0.1.1 is 101 and 1.0.0 is 10000.
# Android refuses to install a build whose versionCode is not higher than the installed
# one, so this has to be derived from the tag and never typed by hand.
#
# Prints "<versionCode> <versionName>" on one line. Accepts a bare version, a tag such
# as android-v0.1.1, or a build tag such as v0.1.0-release-ci4.
set -euo pipefail
raw=${1:?Pass a version or a tag}
version=$(printf '%s' "$raw" | grep -oE '[0-9]+\.[0-9]+\.[0-9]+' | head -1)
[[ -n $version ]] || { echo "no version in '$raw'" >&2; exit 2; }
IFS=. read -r major minor patch <<< "$version"
for part in "$major" "$minor" "$patch"; do
  [[ $part =~ ^[0-9]+$ ]] || { echo "'$version' is not a version" >&2; exit 2; }
done
(( minor < 100 )) || { echo "minor must stay under 100 in '$version'" >&2; exit 2; }
(( patch < 100 )) || { echo "patch must stay under 100 in '$version'" >&2; exit 2; }
code=$(( major * 10000 + minor * 100 + patch ))
# 0.1.0 was published before this scheme existed, as versionCode 1. Keep that number for
# it so the published build maps to itself; every later version follows the formula.
if [[ $version == 0.1.0 ]]; then
  code=1
fi
echo "$code $version"
