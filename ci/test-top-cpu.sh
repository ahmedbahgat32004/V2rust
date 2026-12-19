#!/usr/bin/env bash
# The CPU figure out of a batch of Android `top` samples. The parser is small and it has been
# wrong twice in ways that produced no number at all, so it is tested here against both shapes
# top's header takes: the state letter merged with the CPU column, and the column on its own.
set -euo pipefail
root=$(cd -- "$(dirname -- "$0")/.." && pwd)
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT

# Android's own shape: "S[%CPU]" in the header, two tokens in every row.
cat > "$work/merged.txt" <<'EOF'
Tasks: 323 total,   1 running, 322 sleeping,   0 stopped,   0 zombie
200%cpu  59%user  59%nice  70%sys   0%idle   0%iow   4%irq   7%sirq   0%host
  PID USER         PR  NI VIRT  RES  SHR S[%CPU] %MEM     TIME+ ARGS
 5186 u0_a192      20   0  15G 360M 259M S 29.6  12.0   0:02.27 com.v2rust.client
  524 system       18  -2  15G 308M 169M S 40.7  10.3   0:31.96 system_server
 5186 u0_a192      20   0  15G 361M 259M S  0.0  12.1   0:02.35 com.v2rust.client
 5186 u0_a192      20   0  15G 207M 114M R  1.5   6.9   0:02.66 com.v2rust.client
EOF

# The other shape: a bare %CPU column with the state letter as its own column in the header.
cat > "$work/bare.txt" <<'EOF'
  PID USER         PR  NI VIRT  RES  SHR S %CPU %MEM     TIME+ ARGS
 5186 u0_a192      20   0  15G 360M 259M S  4.0  12.0   0:02.27 com.v2rust.client
 5186 u0_a192      20   0  15G 361M 259M S  0.0  12.1   0:02.35 com.v2rust.client
EOF

got=$(python3 "$root/ci/top-cpu.py" "$work/merged.txt" com.v2rust.client | tr '\n' ' ')
[[ $got == "29.6 0.0 1.5 " ]] || { echo "merged header parsed as '$got', wanted '29.6 0.0 1.5 '" >&2; exit 1; }
got=$(python3 "$root/ci/top-cpu.py" "$work/bare.txt" com.v2rust.client | tr '\n' ' ')
[[ $got == "4.0 0.0 " ]] || { echo "bare header parsed as '$got', wanted '4.0 0.0 '" >&2; exit 1; }
# A file with no header at all is refused by name instead of printing nothing and letting a
# caller take the median of an empty list.
if python3 "$root/ci/top-cpu.py" "$work/bare.txt" com.example.absent > /dev/null 2>&1; then
  echo 'a file with no sample for the package was accepted' >&2
  exit 1
fi
printf 'PASS: the CPU column is read from top header in both of its shapes\n'
