#!/usr/bin/env python3
"""Public proxy for the logos-osm registrar faucet.

The faucet service itself binds loopback only (127.0.0.1:8787); this
proxy is the only public surface. It forwards exactly two routes,
GET /health and POST /claim, caps request bodies, rate-limits per
client IP, and sets X-Forwarded-For itself (overwriting any client
value) so the service's one-claim-per-IP rule sees the real client.
Every other method/path is rejected.

Temporary: the host VPS expires 2026-12-29. Plain HTTP because the
host has no domain/certificate; the payload is a public account id
and a public claim result, no keys or credentials cross this proxy.
Replacement endpoint owed before expiry.
"""
import collections
import http.client
import os
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

BACKEND = ("127.0.0.1", int(os.environ.get("FAUCET_BACKEND_PORT", "8787")))
LISTEN = ("0.0.0.0", int(os.environ.get("FAUCET_PROXY_PORT", "8085")))
MAX_BODY = 4096
# Per-IP request ceilings at the proxy, ahead of the service's own
# one-claim-per-account/IP/global rules: claims are expensive (wallet
# sync + transfer), health is cheap but still bounded.
LIMITS = {"/claim": (10, 3600), "/health": (120, 60)}

_hits = collections.defaultdict(collections.deque)
_lock = threading.Lock()


def rate_limited(ip, path):
    limit, window = LIMITS[path]
    now = time.monotonic()
    with _lock:
        q = _hits[(ip, path)]
        while q and q[0] <= now - window:
            q.popleft()
        if len(q) >= limit:
            return True
        q.append(now)
        return False


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    server_version = "osm-faucet-proxy/1.0"

    def log_message(self, fmt, *args):
        print("%s %s" % (self.address_string(), fmt % args), flush=True)

    def _send(self, code, body, content_type="application/json"):
        self.close_connection = True
        if isinstance(body, str):
            body = body.encode()
        self.send_response(code)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Connection", "close")
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(body)

    def _forward(self, path, body=None):
        ip = self.client_address[0]
        if rate_limited(ip, path):
            self._send(429, '{"ok":false,"message":"Too many faucet requests from this connection. Try again later."}')
            return
        conn = http.client.HTTPConnection(BACKEND[0], BACKEND[1], timeout=150)
        headers = {"X-Forwarded-For": ip}
        if body is not None:
            headers["Content-Type"] = "application/json"
            headers["Content-Length"] = str(len(body))
        try:
            conn.request(self.command, path, body=body, headers=headers)
            resp = conn.getresponse()
            data = resp.read()
            self._send(resp.status, data,
                       resp.getheader("Content-Type") or "application/json")
        except OSError:
            self._send(502, '{"ok":false,"message":"The faucet is unreachable right now. Try again later."}')
        finally:
            conn.close()

    def do_GET(self):
        path = self.path.split("?", 1)[0]
        if path == "/":
            self._send(200, "logos-osm registrar faucet: GET /health, POST /claim\n",
                       "text/plain")
        elif path == "/health":
            self._forward(path)
        else:
            self._send(403, '{"ok":false,"message":"forbidden: only GET /health and POST /claim are served"}')

    def do_POST(self):
        path = self.path.split("?", 1)[0]
        if path != "/claim":
            self._send(403, '{"ok":false,"message":"forbidden: only GET /health and POST /claim are served"}')
            return
        try:
            length = int(self.headers.get("Content-Length") or 0)
        except ValueError:
            length = -1
        if length < 0 or length > MAX_BODY:
            self._send(413, '{"ok":false,"message":"claim request too large"}')
            return
        self._forward(path, self.rfile.read(length) if length else b"")

    def _reject(self):
        self._send(405, '{"ok":false,"message":"method not allowed"}')

    do_HEAD = do_PUT = do_DELETE = do_PATCH = do_OPTIONS = _reject


if __name__ == "__main__":
    ThreadingHTTPServer(LISTEN, Handler).serve_forever()
