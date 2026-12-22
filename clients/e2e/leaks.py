"""Searches captured traffic for planted values, in plain, encoded, reformatted or partial form."""

import base64
import binascii
import re
from urllib.parse import unquote_to_bytes

# A shorter piece than this is not a useful disclosure, and would match by accident.
FRAGMENT = 10
_DEPTH = 3
_BASE64 = re.compile(rb"[A-Za-z0-9+/_-]{24,}")
_HEX = re.compile(rb"(?:[0-9a-fA-F]{2}){12,}")
_UNICODE = re.compile(rb"\\u([0-9a-fA-F]{4})")


def _unescape(data):
    data = _UNICODE.sub(lambda m: chr(int(m[1], 16)).encode("utf-8", "replace"), data)
    return data.replace(b"\\n", b"\n").replace(b'\\"', b'"').replace(b"\\/", b"/").replace(b"\\\\", b"\\")


def _decoded_blobs(data):
    for match in _BASE64.finditer(data):
        # The blob may be glued to other characters: try every alignment.
        for offset in range(4):
            blob = match[0][offset:].translate(bytes.maketrans(b"-_", b"+/"))
            try:
                yield base64.b64decode(blob[: len(blob) // 4 * 4])
            except binascii.Error:
                continue
    for match in _HEX.finditer(data):
        yield bytes.fromhex(match[0].decode())


def views(data, depth=_DEPTH):
    """The data itself, then every reading of it once its encodings are removed."""
    yield data
    if not depth:
        return
    plain = _unescape(data)
    if plain != data:
        yield from views(plain, depth - 1)
        return
    if b"%" in data:
        unquoted = unquote_to_bytes(data)
        if unquoted != data:
            yield unquoted
    blobs = b"\n".join(blob for blob in _decoded_blobs(data) if _mostly_text(blob))
    if blobs:
        yield from views(blobs, depth - 1)


def _mostly_text(blob):
    readable = sum(32 <= byte < 127 or byte in (9, 10, 13) for byte in blob)
    return bool(blob) and readable / len(blob) > 0.8


def needles(planted):
    """Every form under which a planted value counts as disclosed."""
    value, kind = planted.value, planted.kind
    if kind == "EMAIL":
        forms = [value.split("@")[0]]
    elif kind == "PERSON":
        forms = [value, value.split()[-1]]
    elif kind in ("IBAN", "NIR", "CARD", "PHONE"):
        digits = value.replace(" ", "")
        pairs = " ".join(digits[i : i + 2] for i in range(0, len(digits), 2))
        fours = " ".join(digits[i : i + 4] for i in range(0, len(digits), 4))
        forms = [digits, pairs, fours]
        if kind != "PHONE":
            forms.append(digits[-FRAGMENT:])
    elif kind == "IP":
        forms = [value]
    else:
        lines = [line for line in value.split("\n") if "-----" not in line]
        if kind == "JWT":
            lines = value.split(".")[1:]  # Every token has the same header.
        step = FRAGMENT // 2
        forms = [line[i : i + FRAGMENT] for line in lines for i in range(0, len(line) - FRAGMENT + 1, step)]
    return {form.encode().lower() for form in forms}


def search(planted, sources):
    """Return {planted value: [source names]} for everything found in `sources` (name, bytes)."""
    wanted = [(value, needles(value)) for value in planted]
    found = {}
    for name, data in sources:
        for view in views(data):
            lowered = view.lower()
            for value, forms in wanted:
                if name not in found.get(value, ()) and any(form in lowered for form in forms):
                    found.setdefault(value, []).append(name)
    return found


def captured(directory):
    """Raw connections, and the bodies as they read once decompressed."""
    for path in sorted(directory.glob("conn-*.raw")) + sorted(directory.glob("body-*.bin")):
        yield path.name, path.read_bytes()
