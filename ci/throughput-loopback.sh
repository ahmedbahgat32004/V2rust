#!/usr/bin/env bash
# What the core costs when it carries traffic - measured on loopback, and named so.
#
# This is NOT his speed and must never be reported as one. It is the same download
# twice on one machine: once straight from a local HTTP server, once through the
# core as a server and a client on loopback. The difference is the cost this app
# controls - the encryption, the framing, the copy through the socks inbound - with
# the network taken out of it, because the network is not ours to fix.
#
#   ci/throughput-loopback.sh [SIZE_MIB] [CORE]
#
# Exits non-zero when the tunnel keeps less than FLOOR_PCT of the direct rate: a
# regression that halves throughput is a bug, and this is the only measurement in
# the tree that would notice it before he does.
set -euo pipefail
size_mib=${1:-512}
core=${2:-${V2R_CORE:-./built-core/sing-box}}
[[ -x $core ]] || { echo "no core at $core (pass one, or set V2R_CORE)" >&2; exit 2; }
work=$(mktemp -d)
cleanup() { kill $(jobs -p) 2>/dev/null || true; wait 2>/dev/null || true; rm -rf "$work"; }
trap cleanup EXIT
uuid=b831381d-6324-4d53-ad4f-8cda48b30811
http_port=18090
srv_port=18443
socks_port=18080
FLOOR_PCT=${FLOOR_PCT:-40}

cat > "$work/server.json" <<JSON
{"log":{"level":"warn"},
 "inbounds":[{"type":"vless","tag":"in","listen":"127.0.0.1","listen_port":$srv_port,
              "users":[{"uuid":"$uuid","flow":""}]}],
 "outbounds":[{"type":"direct","tag":"direct"}]}
JSON
cat > "$work/client.json" <<JSON
{"log":{"level":"warn"},
 "inbounds":[{"type":"socks","tag":"socks-in","listen":"127.0.0.1","listen_port":$socks_port}],
 "outbounds":[{"type":"vless","tag":"proxy","server":"127.0.0.1","server_port":$srv_port,"uuid":"$uuid"}]}
JSON
"$core" check -c "$work/server.json" >/dev/null
"$core" check -c "$work/client.json" >/dev/null

head -c $((size_mib * 1048576)) /dev/zero > "$work/blob.bin"
python3 -m http.server $http_port --bind 127.0.0.1 --directory "$work" >/dev/null 2>&1 &
"$core" run -c "$work/server.json" > "$work/srv.log" 2>&1 &
srv=$!
"$core" run -c "$work/client.json" > "$work/cli.log" 2>&1 &
cli=$!
sleep 3

cpu_ticks() { awk '{print $14+$15}' "/proc/$1/stat" 2>/dev/null || echo 0; }
t0=$(cpu_ticks "$srv"); t1=$(cpu_ticks "$cli")
direct=$(curl -s -o /dev/null -w '%{speed_download}' "http://127.0.0.1:$http_port/blob.bin")
tunnel=$(curl -s -o /dev/null -w '%{speed_download}' --socks5-hostname "127.0.0.1:$socks_port" "http://127.0.0.1:$http_port/blob.bin")
t2=$(cpu_ticks "$srv"); t3=$(cpu_ticks "$cli")
cpu_ms=$(( ((t2 - t0) + (t3 - t1)) * 10 ))

python3 - "$direct" "$tunnel" "$cpu_ms" "$size_mib" "$FLOOR_PCT" <<'PY'
import sys
direct, tunnel, cpu_ms, size_mib, floor = (float(x) for x in sys.argv[1:6])
d_mib, t_mib = direct / 1048576, tunnel / 1048576
kept = 100 * tunnel / direct if direct else 0
# what the core's own CPU would be at a speed a person actually has: the cost is
# per byte, so the percentage is the same at any line rate that leaves the core
# idle most of the time
per_mib_ms = cpu_ms / size_mib
at_100mbit = per_mib_ms * (100 / 8) / 1000 * 100  # MiB/s at 100 Mbit/s, ms -> % of a core
print(f"loopback direct: {d_mib:.0f} MiB/s")
print(f"loopback tunnel: {t_mib:.0f} MiB/s ({kept:.0f}% of direct)")
print(f"core cost: {cpu_ms:.0f} ms of CPU for {size_mib:.0f} MiB = {per_mib_ms:.2f} ms/MiB")
print(f"at 100 Mbit/s that is {at_100mbit:.1f}% of one core")
if kept < floor:
    print(f"FAIL: the tunnel kept {kept:.0f}% of the direct rate, floor is {floor:.0f}%", file=sys.stderr)
    raise SystemExit(1)
print("throughput: ok (loopback, not his network)")
PY
