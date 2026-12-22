"""Keeps every byte the mock receives, plus a decoded view of each request.

<dir>/conn-0001.raw   bytes exactly as they arrived on one connection (after TLS)
<dir>/body-0001.bin   one request body or WebSocket message, after Content-Encoding
<dir>/requests.jsonl  one line per request or message: method, path, headers, body file
"""

import gzip
import json
import threading
import time
import zlib
from pathlib import Path


class Recorder:
    def __init__(self, directory):
        self.dir = Path(directory)
        self.dir.mkdir(parents=True, exist_ok=True)
        self._lock = threading.Lock()
        self._connections = 0
        self._requests = 0

    def open_connection(self):
        with self._lock:
            self._connections += 1
            number = self._connections
        return number, open(self.dir / f"conn-{number:04d}.raw", "ab", buffering=0)

    def request(self, connection, host, method, path, headers, body, kind="http"):
        with self._lock:
            self._requests += 1
            number = self._requests
            body_file = f"body-{number:04d}.bin"
            (self.dir / body_file).write_bytes(body)
            entry = {
                "n": number,
                "time": round(time.time(), 3),
                "connection": connection,
                "kind": kind,
                "host": host,
                "method": method,
                "path": path,
                "headers": headers,
                "bytes": len(body),
                "body": body_file,
            }
            with open(self.dir / "requests.jsonl", "a", encoding="utf-8") as out:
                out.write(json.dumps(entry) + "\n")
        return number


class Tee:
    """File-like reader that copies everything it reads into a raw capture."""

    def __init__(self, source, copy):
        self._source = source
        self._copy = copy

    def _keep(self, data):
        if data:
            self._copy.write(data)
        return data

    def read(self, size=-1):
        return self._keep(self._source.read(size))

    def readline(self, size=-1):
        return self._keep(self._source.readline(size))

    def close(self):
        self._source.close()
        self._copy.close()

    @property
    def closed(self):
        return self._source.closed


def decode_body(data, encoding):
    """Undo Content-Encoding. Raises ValueError when the encoding is unknown."""
    for name in reversed([e.strip().lower() for e in encoding.split(",") if e.strip()]):
        if name == "identity":
            continue
        if name == "gzip":
            data = gzip.decompress(data)
        elif name == "deflate":
            data = zlib.decompress(data)
        elif name == "zstd":
            import zstandard

            data = zstandard.ZstdDecompressor().decompressobj().decompress(data)
        else:
            raise ValueError(f"unsupported Content-Encoding: {name}")
    return data
