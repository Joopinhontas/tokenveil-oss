"""Server side of RFC 6455, just enough for the Responses API over WebSocket."""

import base64
import hashlib
import struct

_GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"
TEXT, BINARY, CLOSE, PING, PONG = 1, 2, 8, 9, 10


def accept_key(key):
    return base64.b64encode(hashlib.sha1((key + _GUID).encode()).digest()).decode()


def send(wfile, payload, opcode=TEXT):
    if isinstance(payload, str):
        payload = payload.encode()
    size = len(payload)
    if size < 126:
        head = struct.pack("!BB", 0x80 | opcode, size)
    elif size < 1 << 16:
        head = struct.pack("!BBH", 0x80 | opcode, 126, size)
    else:
        head = struct.pack("!BBQ", 0x80 | opcode, 127, size)
    wfile.write(head + payload)
    wfile.flush()


def messages(rfile, wfile):
    """Yield complete text or binary messages until the peer closes."""
    parts = []
    while True:
        head = rfile.read(2)
        if len(head) < 2:
            return
        final, opcode, size = head[0] & 0x80, head[0] & 0x0F, head[1] & 0x7F
        if size == 126:
            size = struct.unpack("!H", rfile.read(2))[0]
        elif size == 127:
            size = struct.unpack("!Q", rfile.read(8))[0]
        mask = rfile.read(4) if head[1] & 0x80 else bytes(4)
        data = rfile.read(size)
        repeated = (mask * (size // 4 + 1))[:size]
        data = (int.from_bytes(data, "big") ^ int.from_bytes(repeated, "big")).to_bytes(size, "big")
        if opcode == CLOSE:
            send(wfile, data[:2], CLOSE)
            return
        if opcode == PING:
            send(wfile, data, PONG)
        elif opcode in (0, TEXT, BINARY):
            parts.append(data)
            if final:
                yield b"".join(parts)
                parts = []
