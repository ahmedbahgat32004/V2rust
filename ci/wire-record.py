"""A loopback endpoint that writes down the first bytes a client actually sent.

The ALPN gate next to this one answers one question - which protocols a TLS
client offered - and it is the best thing in the tree because it runs the real
core and asserts what came out of it. This is the same shape for the transports
where the question is not the ALPN list but the request itself: does the path
reach the wire, does the service name, does the host header.

It answers nothing and completes no handshake. It reads the first bytes of the
first connection, writes them down as hex and as text, and closes. A client that
needs a reply to send its request is not measured here: this is a recorder, and
a gate that needs a server is a different test.

Usage: wire-record.py --port 20051 --out seen.json [--want 1] [--timeout 120]
"""
import argparse, json, socket, sys, time


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", type=int, required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--want", type=int, default=1)
    ap.add_argument("--timeout", type=int, default=120)
    ap.add_argument("--bytes", type=int, default=2048)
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
            # Read until the client stops sending, not until a line ends: an
            # HTTP/1 request arrives in one write, and an HTTP/2 client sends its
            # preface and then its frames in separate writes. Breaking at the
            # first CRLF kept the preface and threw the HEADERS frame away, which
            # is exactly the thing a grpc gate has to see.
            c.settimeout(0.4)
            data = b""
            while len(data) < a.bytes:
                try:
                    chunk = c.recv(a.bytes)
                except socket.timeout:
                    break
                if not chunk:
                    break
                data += chunk
            seen.append({"hex": data.hex(), "text": data.decode("latin-1")})
        except Exception as e:
            seen.append({"error": type(e).__name__})
        finally:
            try:
                c.close()
            except Exception:
                pass
        open(a.out, "w").write(json.dumps(seen))
    srv.close()
    print("recorded %d connection(s)" % len(seen))
    return 0 if seen else 1


if __name__ == "__main__":
    sys.exit(main())
