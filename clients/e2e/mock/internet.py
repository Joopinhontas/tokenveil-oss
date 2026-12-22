"""A fake internet for a container without network.

Every DNS name resolves to 127.0.0.1, and every HTTPS or HTTP connection lands on the mock
provider, with a certificate issued on the fly. So a client that tries to reach a host outside its
configured base URL succeeds, and what it would have sent is recorded.
"""

import socket
import ssl
import struct
import subprocess
import threading
from pathlib import Path


class Authority:
    """Issues one certificate per requested server name from a throwaway CA."""

    def __init__(self, directory):
        self.dir = Path(directory)
        self.dir.mkdir(parents=True, exist_ok=True)
        self.ca = self.dir / "ca.crt"
        self._key = self.dir / "ca.pem"
        self._lock = threading.Lock()
        self._contexts = {}
        self._openssl("req", "-x509", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:P-256", "-nodes", "-days", "2",
                      "-subj", "/CN=TokenVeil test CA", "-keyout", self._key, "-out", self.ca)  # fmt: skip

    @staticmethod
    def _openssl(*args):
        subprocess.run(["openssl", *map(str, args)], check=True, capture_output=True)

    def _context(self, name):
        with self._lock:
            if name not in self._contexts:
                key, cert = self.dir / f"{name}.pem", self.dir / f"{name}.crt"
                self._openssl("req", "-x509", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:P-256", "-nodes", "-days", "2",
                              "-subj", "/CN=mock", "-addext", f"subjectAltName=DNS:{name}",
                              "-addext", "basicConstraints=critical,CA:FALSE",
                              "-CA", self.ca, "-CAkey", self._key, "-keyout", key, "-out", cert)  # fmt: skip
                context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
                context.load_cert_chain(cert, key)
                self._contexts[name] = context
            return self._contexts[name]

    def certificate(self, name):
        """Paths of the certificate and of the key of `name`, for a real server."""
        self._context(name)
        return self.dir / f"{name}.crt", self.dir / f"{name}.pem"

    def server_context(self):
        context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)

        def choose(connection, name, _context):
            connection.context = self._context(name or "localhost")

        context.sni_callback = choose
        return context


def serve_dns(names, address=("127.0.0.1", 53)):
    """Answer every A query with 127.0.0.1 and append each queried name to the file `names`."""
    server = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    server.bind(address)
    seen = set()
    while True:
        query, client = server.recvfrom(1500)
        labels, at = [], 12
        while query[at]:
            labels.append(query[at + 1 : at + 1 + query[at]].decode("ascii", "replace"))
            at += 1 + query[at]
        question = query[12 : at + 5]
        is_a = question[-4:-2] == b"\x00\x01"
        name = ".".join(labels)
        if name not in seen:
            seen.add(name)
            with open(names, "a", encoding="utf-8") as out:
                out.write(name + "\n")
        header = query[:2] + struct.pack("!HHHHH", 0x8180, 1, int(is_a), 0, 0)
        answer = b"\xc0\x0c" + struct.pack("!HHIH", 1, 1, 60, 4) + bytes([127, 0, 0, 1]) if is_a else b""
        server.sendto(header + question + answer, client)
