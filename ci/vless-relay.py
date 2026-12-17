#!/usr/bin/env python3
"""A test-only VLESS relay for the CI network gate.

The emulator has no real VPN server to talk to, so this stands in for one on the
runner: it speaks just enough of VLESS to accept what the app's own generated config
sends, and it answers two destinations itself so the test needs no internet.

  port 53  -> the DNS responder in this file, which answers every A query with
              127.0.0.1 and every AAAA query with no answer, so the core falls back
              to IPv4 exactly as it would on a v4-only network.
  port 80  -> the banner responder in this file, which writes one known line as soon
              as a stream opens, so the test needs no working HTTP client on the
              device: connecting is the whole test.

Anything else is relayed to the address the client asked for. Every stream is logged
so the smoke test can prove traffic really crossed the tunnel.

This is a test double. It is not shipped in the APK and it is not a VPN server.
"""
import argparse
import socket
import socketserver
import struct
import sys
import threading

# The user id of the throwaway server the CI build seeds.
UUID = bytes.fromhex("11111111222233334444555555555555")
BANNER = b"v2rust network gate\n"


def read_exact(sock, count):
    data = b""
    while len(data) < count:
        chunk = sock.recv(count - len(data))
        if not chunk:
            raise ConnectionError("short read")
        data += chunk
    return data


def log(message):
    print(message, flush=True)


def question_end(query):
    """The offset just past the first question, or None when the packet is malformed."""
    offset = 12
    while offset < len(query):
        length = query[offset]
        if length == 0:
            offset += 1
            return offset + 4 if offset + 4 <= len(query) else None
        if length & 0xC0:
            offset += 2
            return offset + 4 if offset + 4 <= len(query) else None
        offset += 1 + length
    return None


def dns_response(query):
    """Answers one query: A gets 127.0.0.1, anything else gets no answer."""
    end = question_end(query)
    if end is None:
        return None
    qtype, qclass = struct.unpack(">HH", query[end - 4:end])
    question = query[12:end]
    if qtype == 1:
        header = query[:2] + b"\x81\x80" + struct.pack(">HHHH", 1, 1, 0, 0)
        answer = b"\xc0\x0c" + struct.pack(">HHIH", 1, 1, 30, 4) + socket.inet_aton("127.0.0.1")
        log(f"dns query type={qtype} class={qclass} answered A 127.0.0.1")
        return header + question + answer
    header = query[:2] + b"\x81\x80" + struct.pack(">HHHH", 1, 0, 0, 0)
    log(f"dns query type={qtype} class={qclass} answered empty")
    return header + question


class DnsOverTcp(socketserver.BaseRequestHandler):
    def handle(self):
        # DNS over TCP keeps the connection open and may carry several queries.
        while True:
            try:
                length = struct.unpack(">H", read_exact(self.request, 2))[0]
                reply = dns_response(read_exact(self.request, length))
            except (ConnectionError, OSError, struct.error):
                return
            if reply is None:
                return
            try:
                self.request.sendall(struct.pack(">H", len(reply)) + reply)
            except OSError:
                return


# What the gate's subscription URL serves: two nodes this core can dial, one it cannot,
# and the account line a provider reports. Plain text, not base64, so the same payload
# exercises the text path; the base64 path is covered on the host.
SUBSCRIPTION = (
    "subscription-userinfo: upload=52428800; download=1073741824; total=53687091200;"
    " expire=1767225600\n"
    "vless://22222222-3333-4444-5555-666666666666@sub.example:443?type=ws&security=tls"
    "&path=%2Fws#Amsterdam\n"
    "vless://33333333-4444-5555-6666-777777777777@sub.example:443?type=tcp&security=tls"
    "#Stockholm\n"
    "vless://44444444-5555-6666-7777-888888888888@sub.example:443?type=xhttp&security=tls"
    "#Unsupported%20xhttp\n"
)


class Banner(socketserver.BaseRequestHandler):
    """Answers the moment a stream opens: the device needs no HTTP client to be tested.

    One path is a real HTTP response - the subscription the app fetches by URL - and every
    other request gets the bare banner, which is what the tunnel tests read.
    """

    def handle(self):
        try:
            first = self.request.recv(2048)
        except OSError:
            first = b""
        # A subscription that answers with a redirect to a plaintext address. The app has to
        # refuse it: a link that opens in https and then hands the fetch to http puts the
        # account's token on the wire in the clear, which is what the https rule is for.
        if b"/redirect" in first.split(b"\r\n")[0]:
            log("subscription redirect to plaintext served")
            try:
                self.request.sendall(
                    b"HTTP/1.1 302 Found\r\nLocation: http://10.0.2.2:8081/sub\r\n"
                    b"Content-Length: 0\r\nConnection: close\r\n\r\n"
                )
                self.request.shutdown(socket.SHUT_WR)
            except OSError:
                pass
            return
        if b"/sub" in first.split(b"\r\n")[0]:
            body = SUBSCRIPTION.encode()
            head = (
                b"HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\n"
                b"Content-Length: " + str(len(body)).encode() + b"\r\nConnection: close\r\n\r\n"
            )
            log(f"subscription served {len(body)} bytes")
            try:
                self.request.sendall(head + body)
                self.request.shutdown(socket.SHUT_WR)
            except OSError:
                pass
            return
        log("banner requested")
        try:
            self.request.sendall(BANNER)
            self.request.shutdown(socket.SHUT_WR)
        except OSError:
            pass


class Server(socketserver.ThreadingTCPServer):
    # A rerun must be able to bind the same ports while the old sockets time out.
    allow_reuse_address = True
    daemon_threads = True


def splice(source, sink):
    try:
        while True:
            chunk = source.recv(65536)
            if not chunk:
                break
            sink.sendall(chunk)
    except (ConnectionError, OSError):
        pass
    finally:
        for sock in (source, sink):
            try:
                sock.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass


def serve_client(client, dns_port, http_port):
    upstream = None
    try:
        version = read_exact(client, 1)[0]
        if read_exact(client, 16) != UUID:
            log("rejected: wrong user id")
            return
        addon_length = read_exact(client, 1)[0]
        if addon_length:
            read_exact(client, addon_length)
        command = read_exact(client, 1)[0]
        if command != 1:
            log(f"rejected: command {command} is not TCP")
            return
        port = struct.unpack(">H", read_exact(client, 2))[0]
        kind = read_exact(client, 1)[0]
        if kind == 1:
            host = socket.inet_ntoa(read_exact(client, 4))
        elif kind == 3:
            host = read_exact(client, read_exact(client, 1)[0]).decode("ascii", "replace")
        elif kind == 4:
            host = socket.inet_ntop(socket.AF_INET6, read_exact(client, 16))
        else:
            log(f"rejected: address type {kind}")
            return
        if port == 53:
            target = ("127.0.0.1", dns_port)
        elif port == 80:
            target = ("127.0.0.1", http_port)
        else:
            target = (host, port)
        upstream = socket.create_connection(target, timeout=10)
        log(f"stream v={version} to {host}:{port} -> {target[0]}:{target[1]}")
        client.sendall(b"\x00\x00")
        threading.Thread(target=splice, args=(client, upstream), daemon=True).start()
        splice(upstream, client)
    except (ConnectionError, OSError, IndexError) as problem:
        log(f"stream failed: {problem.__class__.__name__}")
    finally:
        for sock in (client, upstream):
            if sock is not None:
                try:
                    sock.close()
                except OSError:
                    pass


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--port", type=int, default=8443)
    parser.add_argument("--dns-port", type=int, default=5353)
    parser.add_argument("--http-port", type=int, default=8081)
    args = parser.parse_args()

    dns = Server(("127.0.0.1", args.dns_port), DnsOverTcp)
    threading.Thread(target=dns.serve_forever, daemon=True).start()
    web = Server(("127.0.0.1", args.http_port), Banner)
    threading.Thread(target=web.serve_forever, daemon=True).start()

    listener = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    listener.bind(("0.0.0.0", args.port))
    listener.listen(16)
    log(f"relay listening on {args.port}, dns {args.dns_port}, http {args.http_port}")
    while True:
        client, _ = listener.accept()
        threading.Thread(
            target=serve_client, args=(client, args.dns_port, args.http_port), daemon=True
        ).start()


if __name__ == "__main__":
    try:
        main()
    except KeyboardInterrupt:
        sys.exit(0)
