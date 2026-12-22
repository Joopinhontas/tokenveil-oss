#!/usr/bin/env python3
"""Mock Anthropic and OpenAI provider that drives real coding agents and records what it receives.

    python3 clients/e2e/mock/mock_provider.py --port 8640 --record "$(mktemp -d)"

Standard library only, except `zstandard` when a client compresses with zstd.
"""

import argparse
import json
import sys
import traceback
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import wire_anthropic
import wire_openai
import websocket
from recorder import Recorder, Tee, decode_body
from scripts import answer


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    recorder = None

    def setup(self):
        super().setup()
        self.connection_number, raw = self.recorder.open_connection()
        self.rfile = Tee(self.rfile, raw)
        # Responses of previous WebSocket turns, by id: the client then sends only what is new.
        self.ws_history = {}

    def log_message(self, *args):
        """The recorder is the log."""

    def do_GET(self):
        if self.headers.get("Upgrade", "").lower() == "websocket":
            return self._websocket()
        return self._handle(b"")

    do_HEAD = do_DELETE = do_GET

    def do_POST(self):
        self._handle(self._read_body())

    do_PUT = do_PATCH = do_POST

    def _read_body(self):
        if "chunked" in self.headers.get("Transfer-Encoding", "").lower():
            parts = []
            while size := int(self.rfile.readline().split(b";")[0], 16):
                parts.append(self.rfile.read(size))
                self.rfile.readline()
            while self.rfile.readline().strip():
                pass
            data = b"".join(parts)
        else:
            data = self.rfile.read(int(self.headers.get("Content-Length", 0)))
        return decode_body(data, self.headers.get("Content-Encoding", ""))

    def _record(self, body, kind="http"):
        host = self.headers.get("Host", "")
        self.recorder.request(self.connection_number, host, self.command, self.path, self.headers.items(), body, kind)

    def _handle(self, body):
        self._record(body)
        path = self.path.split("?")[0].rstrip("/")
        try:
            self._route(path, body)
        except (wire_anthropic.Rejected, wire_openai.Rejected) as reason:
            wire = wire_anthropic if "messages" in path else wire_openai
            print(f"REJECTED {self.path}: {reason}", file=sys.stderr, flush=True)
            self._json(wire.error(str(reason)), 400)
        except (BrokenPipeError, ConnectionResetError):
            self.close_connection = True

    def _route(self, path, body):
        if self.command == "POST" and path.endswith("/messages"):
            request = json.loads(body)
            reply = answer(wire_anthropic.parse(request))
            if request.get("stream"):
                return self._sse(wire_anthropic.stream(request, reply))
            return self._json(wire_anthropic.plain(request, reply))
        if self.command == "POST" and path.endswith("/messages/count_tokens"):
            return self._json(wire_anthropic.count_tokens(json.loads(body)))
        if self.command == "POST" and path.endswith("/responses/compact"):
            request = json.loads(body)
            return self._json(wire_openai.compacted(request, answer(wire_openai.parse(request))))
        if self.command == "POST" and path.endswith("/responses"):
            request = json.loads(body)
            full = wire_openai.response(request, answer(wire_openai.parse(request)))
            if request.get("stream"):
                return self._sse((event["type"], event) for event in wire_openai.events(full))
            return self._json(full)
        if self.command == "GET" and path.endswith("/models"):
            return self._json((wire_anthropic if "anthropic-version" in self.headers else wire_openai).models())
        return self._json(wire_openai.error(f"unknown route {self.command} {path}"), 404)

    def _json(self, payload, status=200):
        data = json.dumps(payload).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(data)

    def _sse(self, events):
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream; charset=utf-8")
        self.send_header("Transfer-Encoding", "chunked")
        self.end_headers()
        for name, payload in events:
            data = f"event: {name}\ndata: {json.dumps(payload, ensure_ascii=False)}\n\n".encode()
            self.wfile.write(b"%x\r\n%s\r\n" % (len(data), data))
            self.wfile.flush()
        self.wfile.write(b"0\r\n\r\n")

    def _websocket(self):
        self._record(b"", "websocket-upgrade")
        self.close_connection = True
        if not self.path.split("?")[0].endswith("/responses"):
            return self._json(wire_openai.error("unknown route"), 404)
        self.send_response(101)
        self.send_header("Upgrade", "websocket")
        self.send_header("Connection", "Upgrade")
        self.send_header("Sec-WebSocket-Accept", websocket.accept_key(self.headers["Sec-WebSocket-Key"]))
        self.end_headers()
        for message in websocket.messages(self.rfile, self.wfile):
            self._record(message, "websocket-message")
            request = json.loads(message)
            history = self.ws_history.get(request.get("previous_response_id"), [])
            request["input"] = history + request.get("input", [])
            try:
                full = wire_openai.response(request, answer(wire_openai.parse(request)))
            except wire_openai.Rejected as reason:
                websocket.send(self.wfile, json.dumps({"type": "error", "status": 400, **wire_openai.error(str(reason))}))
                continue
            # `generate: false` only warms the connection up.
            if request.get("generate") is False:
                full["output"] = []
            self.ws_history[full["id"]] = request["input"] + full["output"]
            for event in wire_openai.events(full):
                websocket.send(self.wfile, json.dumps(event, ensure_ascii=False))


class Server(ThreadingHTTPServer):
    daemon_threads = True

    def handle_error(self, request, client_address):
        if not isinstance(sys.exception(), (ConnectionError, TimeoutError)):
            traceback.print_exc()


def serve(recorder, address, tls=None):
    """Build a server that records into `recorder`. The caller runs `serve_forever`."""
    server = Server(address, type("BoundHandler", (Handler,), {"recorder": recorder}))
    if tls:
        server.socket = tls.wrap_socket(server.socket, server_side=True, do_handshake_on_connect=False)
    return server


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--port", type=int, default=8640)
    parser.add_argument("--record", required=True, help="directory that receives the captured traffic")
    args = parser.parse_args()
    server = serve(Recorder(args.record), (args.host, args.port))
    print(f"mock provider on http://{args.host}:{args.port}, recording to {args.record}", flush=True)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
