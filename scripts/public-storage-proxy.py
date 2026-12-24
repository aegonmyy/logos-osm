#!/usr/bin/env python3
"""Read-only public proxy for logos-osm Logos Storage blobs.

Allows only GET /api/storage/v1/data/<CID>/network/stream and forwards to
the local storage nodes (8080 holds the fresh mirrors, 8083 the announced
node with the original region set). Every other method/path is rejected,
so upload/delete/debug/admin API surface is not exposed on this port.
Temporary: the host VPS expires 2026-12-29.
"""
import http.client
import re
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

BACKENDS = [8080, 8083]
PATH_RE = re.compile(r"^/api/storage/v1/data/([A-Za-z0-9]{20,128})/network/stream$")
CHUNK = 256 * 1024


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    server_version = "osm-readonly-proxy/1.0"

    def log_message(self, fmt, *args):
        print("%s %s" % (self.address_string(), fmt % args), flush=True)

    def _reject(self, code, msg):
        self.close_connection = True
        body = (msg + "\n").encode()
        self.send_response(code)
        self.send_header("Content-Type", "text/plain")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Connection", "close")
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(body)

    def do_GET(self):
        if self.path == "/":
            body = b"logos-osm read-only storage endpoint: GET /api/storage/v1/data/<CID>/network/stream\n"
            self.send_response(200)
            self.send_header("Content-Type", "text/plain")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            return
        m = PATH_RE.match(self.path.split("?", 1)[0])
        if not m:
            self._reject(403, "forbidden: only GET /api/storage/v1/data/<CID>/network/stream is served")
            return
        cid = m.group(1)
        for port in BACKENDS:
            conn = http.client.HTTPConnection("127.0.0.1", port, timeout=60)
            try:
                conn.request("GET", "/api/storage/v1/data/%s" % cid)
                resp = conn.getresponse()
            except OSError:
                conn.close()
                continue
            if resp.status == 404:
                resp.read()
                conn.close()
                continue
            if resp.status != 200:
                resp.read()
                conn.close()
                self._reject(502, "backend error %d" % resp.status)
                return
            self.send_response(200)
            for h in ("Content-Length", "Content-Type", "Content-Disposition"):
                v = resp.getheader(h)
                if v:
                    self.send_header(h, v)
            self.send_header("X-OSM-Read-Only", "1")
            self.end_headers()
            try:
                while True:
                    data = resp.read(CHUNK)
                    if not data:
                        break
                    self.wfile.write(data)
            except (BrokenPipeError, ConnectionResetError):
                pass
            finally:
                conn.close()
            return
        self._reject(404, "cid not found on this node")

    def do_HEAD(self):
        self._reject(405, "method not allowed: use GET")

    do_POST = do_PUT = do_DELETE = do_PATCH = do_OPTIONS = do_HEAD


if __name__ == "__main__":
    ThreadingHTTPServer(("0.0.0.0", 8082), Handler).serve_forever()
