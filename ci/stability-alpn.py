"""A loopback TLS endpoint that records what ALPN a client offers.

The gate for the defect that cost a whole day: a WebSocket request is an
HTTP/1.1 upgrade, so a ws outbound must never offer h2. Our client offered
["h2","http/1.1"], the server picked h2, the upgrade was rejected and every
proxied connection closed with an empty reply.

This listener offers both protocols, exactly as the real server did, and writes
down which one the client negotiated. A client that offers h2 gets h2 and the
run fails; a client that offers http/1.1 only gets http/1.1 and it passes.

Usage: stability-alpn.py --port 20041 --out seen.json --cert cert.pem --key key.pem [--want N]
"""
import argparse, json, socket, ssl, sys, threading, time


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", type=int, required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--cert", required=True)
    ap.add_argument("--key", required=True)
    ap.add_argument("--want", type=int, default=1)
    ap.add_argument("--timeout", type=int, default=120)
    a = ap.parse_args()

    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    ctx.load_cert_chain(a.cert, a.key)
    # the same list the real server offered
    ctx.set_alpn_protocols(["h2", "http/1.1"])

    srv = socket.socket()
    srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    srv.bind(("127.0.0.1", a.port))
    srv.listen(8)
    srv.settimeout(a.timeout)

    seen = []
    open(a.out, "w").write(json.dumps(seen))

    deadline = time.time() + a.timeout
    while len(seen) < a.want and time.time() < deadline:
        try:
            c, _ = srv.accept()
        except socket.timeout:
            break
        try:
            s = ctx.wrap_socket(c, server_side=True)
            seen.append(s.selected_alpn_protocol())
            s.close()
        except Exception as e:  # a handshake that failed is also an answer
            seen.append("handshake failed: %s" % type(e).__name__)
        open(a.out, "w").write(json.dumps(seen))
    srv.close()
    print("negotiated: %s" % json.dumps(seen))
    return 0 if seen else 1


if __name__ == "__main__":
    sys.exit(main())
