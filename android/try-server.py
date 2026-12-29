"""What try-update.sh gets the next version from. It breaks the first download
off in the middle, the app has to come back for the rest."""
import http.server
import pathlib
import sys

folder = pathlib.Path(sys.argv[1])
broken = False


class Server(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        global broken
        data = (folder / pathlib.Path(self.path).name).read_bytes()
        start = 0
        asked = self.headers.get("Range")
        if asked and self.headers.get("If-Range") == '"trial"':
            start = int(asked.removeprefix("bytes=").rstrip("-"))
            self.send_response(206)
            self.send_header("Content-Range", f"bytes {start}-{len(data) - 1}/{len(data)}")
        else:
            self.send_response(200)
        self.send_header("ETag", '"trial"')
        self.send_header("Content-Length", str(len(data) - start))
        self.end_headers()
        if self.path.endswith(".apk") and not broken:
            broken = True
            self.wfile.write(data[: len(data) // 2])
            print("broke off", flush=True)
            return
        self.wfile.write(data[start:])
        if start:
            print("sent the rest from", start, flush=True)


http.server.ThreadingHTTPServer(("", 8000), Server).serve_forever()
