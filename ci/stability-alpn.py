"""A loopback endpoint that reads which ALPN protocols a TLS client offers.

The gate for the defect that cost a whole day: a WebSocket request is an
HTTP/1.1 upgrade, so a ws outbound must never offer h2. Our client offered
["h2","http/1.1"], the server picked h2, the upgrade was rejected and every
proxied connection closed with an empty reply - with the dial counters healthy.

This reads the ClientHello itself, byte by byte, and writes down the ALPN list
the client offered. It deliberately does not complete a TLS handshake: a
certificate would add a second reason for a failure, and the question here is
only what the client offered. It answers with a TLS alert and closes.

Usage: stability-alpn.py --port 20041 --out seen.json [--want N] [--timeout S]
"""
import argparse, json, socket, struct, sys, time


def read_alpn(data: bytes):
    """The ALPN protocol list from a ClientHello, or None when it has none."""
    # TLS record: type(1) version(2) length(2)
    if len(data) < 5 or data[0] != 0x16:
        return None
    body = data[5:]
    # handshake: type(1) length(3)
    if len(body) < 4 or body[0] != 0x01:
        return None
    body = body[4:]
    # legacy_version(2) random(32)
    i = 34
    if len(body) < i + 1:
        return None
    sid_len = body[i]
    i += 1 + sid_len
    if len(body) < i + 2:
        return None
    cs_len = struct.unpack(">H", body[i : i + 2])[0]
    i += 2 + cs_len
    if len(body) < i + 1:
        return None
    comp_len = body[i]
    i += 1 + comp_len
    if len(body) < i + 2:
        return None
    ext_total = struct.unpack(">H", body[i : i + 2])[0]
    i += 2
    end = min(len(body), i + ext_total)
    while i + 4 <= end:
        etype, elen = struct.unpack(">HH", body[i : i + 4])
        i += 4
        ext = body[i : i + elen]
        i += elen
        if etype != 16:  # ALPN
            continue
        if len(ext) < 2:
            return []
        out, j = [], 2
        while j < len(ext):
            n = ext[j]
            j += 1
            out.append(ext[j : j + n].decode("ascii", "replace"))
            j += n
        return out
    return []


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", type=int, required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--want", type=int, default=1)
    ap.add_argument("--timeout", type=int, default=120)
    a = ap.parse_args()

    srv = socket.socket()
    srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    srv.bind(("127.0.0.1", a.port))
    srv.listen(8)
    srv.settimeout(10)

    seen = []
    open(a.out, "w").write(json.dumps(seen))
    deadline = time.time() + a.timeout
    while len(seen) < a.want and time.time() < deadline:
        try:
            c, _ = srv.accept()
        except socket.timeout:
            continue
        try:
            c.settimeout(10)
            data = b""
            while len(data) < 4096:
                chunk = c.recv(4096)
                if not chunk:
                    break
                data += chunk
                alpn = read_alpn(data)
                if alpn is not None:
                    seen.append(alpn)
                    break
            # a TLS alert: handshake_failure. Nothing here completes a handshake.
            try:
                c.sendall(b"\x15\x03\x03\x00\x02\x02\x28")
            except Exception:
                pass
        except Exception as e:
            seen.append("no client hello: %s" % type(e).__name__)
        finally:
            try:
                c.close()
            except Exception:
                pass
        open(a.out, "w").write(json.dumps(seen))
    srv.close()
    print("offered: %s" % json.dumps(seen))
    return 0 if seen else 1


if __name__ == "__main__":
    sys.exit(main())
