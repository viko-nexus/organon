"""A stand-in for GitHub's REST API, so a replay reaches no real GitHub.

    python3 -I app-rs/scripts/fake-github-api.py <port> <fixtures.json>

The fixtures map "<METHOD> <raw path>" to {"status", "headers", "body"}; a string body is sent
as it is, anything else as JSON. A request without the fixture token gets GitHub's 401, an
unknown path GitHub's 404.
"""

import json
import sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

TOKEN = "token fixture-token"
NOT_FOUND = {"message": "Not Found", "documentation_url": "https://docs.github.com/rest", "status": "404"}
BAD_CREDENTIALS = {"message": "Bad credentials", "documentation_url": "https://docs.github.com/rest", "status": "401"}


def serve(port, fixtures):
    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            if self.headers.get("authorization") != TOKEN:
                return self.answer(401, {}, BAD_CREDENTIALS)
            fixture = fixtures.get(f"GET {self.path}")
            if fixture is None:
                return self.answer(404, {}, NOT_FOUND)
            self.answer(fixture.get("status", 200), fixture.get("headers", {}), fixture["body"])

        def answer(self, status, headers, body):
            raw = body.encode() if isinstance(body, str) else json.dumps(body).encode()
            self.send_response(status)
            if "content-type" not in {k.lower() for k in headers}:
                self.send_header("content-type", "application/json; charset=utf-8")
            for name, value in headers.items():
                self.send_header(name, value)
            self.send_header("content-length", str(len(raw)))
            self.end_headers()
            self.wfile.write(raw)

        def log_message(self, *_):
            pass

    ThreadingHTTPServer(("127.0.0.1", port), Handler).serve_forever()


if __name__ == "__main__":
    with open(sys.argv[2], encoding="utf-8") as f:
        serve(int(sys.argv[1]), json.load(f))
