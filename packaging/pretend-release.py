#!/usr/bin/env python3
"""A pretend GitHub with one release, to try updates without publishing anything.

usage: pretend-release.py VERSION DIR [PORT]
Then start Nyckel with NYCKEL_UPDATE_FROM=http://127.0.0.1:PORT (8099 unless given). Every file in DIR is a download.
"""
import hashlib, http.server, pathlib, socketserver, sys

version, folder, port = sys.argv[1], pathlib.Path(sys.argv[2]), int(sys.argv[3]) if len(sys.argv) > 3 else 8099
files = {f.name: f for f in folder.iterdir() if f.is_file()}
sums = "".join(f"{hashlib.sha256(f.read_bytes()).hexdigest()}  {n}\n" for n, f in sorted(files.items())).encode()


class Hub(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        name = self.path.removeprefix(f"/releases/download/v{version}/")
        if self.path == "/releases/latest":
            self.send_response(302); self.send_header("Location", f"http://127.0.0.1:{port}/releases/tag/v{version}"); body = b""
        elif name == "SHA256SUMS" or name in files:
            self.send_response(200); body = sums if name == "SHA256SUMS" else files[name].read_bytes()
        else:
            self.send_response(404); body = b""
        self.send_header("Content-Length", str(len(body))); self.end_headers()
        if self.command == "GET":
            self.wfile.write(body)

    do_HEAD = do_GET


# Not HTTPServer: that one looks up this computer's name first, which takes up to a minute on a Mac.
socketserver.ThreadingTCPServer.allow_reuse_address = True
socketserver.ThreadingTCPServer(("127.0.0.1", port), Hub).serve_forever()
