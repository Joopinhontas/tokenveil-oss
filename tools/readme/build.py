#!/usr/bin/env python3
"""Draws the pictures of README.md and README.fr.md into docs/images.

    pip install fonttools brotli uharfbuzz
    tools/readme/build.py FONTS

FONTS is a folder with Archivo (`archivo-latin-wdth-normal.woff2`) and
JetBrains Mono (`jetbrains-mono-latin-wght-normal.woff2`), both under the SIL
Open Font License. Texts become outlines: a picture needs no font and loads
nothing, which is also what Git forges require.
"""

import io
import sys
from functools import cache
from pathlib import Path

import uharfbuzz as hb
from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont

FONTS = Path(sys.argv[1])
OUT = Path(__file__).resolve().parents[2] / "docs" / "images"

# Colours of the web application (web/src/styles).
THEMES = {
    "light": {
        "ground": "#e6e1d6", "sheet": "#fbfaf7", "raised": "#ffffff", "veiled": "#e8ebf8",
        "ink": "#1c1912", "ink2": "#504a3d", "ink3": "#686153", "line": "#d6cfc0",
        "veil": "#2b3fae", "solid": "#2f45bd", "mark": "#c9d0f2", "veilline": "#c3cbee",
        "skeleton": "#d8d1c2",
    },
    "dark": {
        "ground": "#110f0b", "sheet": "#1a1813", "raised": "#25221b", "veiled": "#161a2b",
        "ink": "#ece8e1", "ink2": "#bcb4a4", "ink3": "#9d9585", "line": "#363126",
        "veil": "#aebcff", "solid": "#4358cf", "mark": "#38427c", "veilline": "#323b68",
        "skeleton": "#2f2b22",
    },
}

STYLES = {
    "display": ("archivo-latin-wdth-normal.woff2", {"wght": 700, "wdth": 120}),
    "bold": ("archivo-latin-wdth-normal.woff2", {"wght": 650, "wdth": 100}),
    "text": ("archivo-latin-wdth-normal.woff2", {"wght": 430, "wdth": 100}),
    "token": ("archivo-latin-wdth-normal.woff2", {"wght": 650, "wdth": 92}),
    "mono": ("jetbrains-mono-latin-wght-normal.woff2", {"wght": 450}),
}


@cache
def font(style):
    name, axes = STYLES[style]
    face = instantiateVariableFont(TTFont(FONTS / name), axes)
    face.flavor = None
    data = io.BytesIO()
    face.save(data)
    return face, hb.Font(hb.Face(data.getvalue()))


def shape(text, style):
    face, shaper = font(style)
    buffer = hb.Buffer()
    buffer.add_str(text)
    buffer.guess_segment_properties()
    hb.shape(shaper, buffer, {"liga": False, "calt": False})
    missing = [i.cluster for i in buffer.glyph_infos if i.codepoint == 0]
    if missing:
        raise SystemExit(f"{style} has no glyph for {text[missing[0]]!r}")
    return face, buffer


def width(text, size, style="text", track=0.0):
    face, buffer = shape(text, style)
    units = sum(p.x_advance for p in buffer.glyph_positions)
    return units * size / face["head"].unitsPerEm + track * len(text)


def write(text, x, y, size, fill, style="text", track=0.0, attrs=""):
    """One line of text as a single outline, baseline at `y`."""
    face, buffer = shape(text, style)
    glyphs, order = face.getGlyphSet(), face.getGlyphOrder()
    scale = size / face["head"].unitsPerEm
    pen = SVGPathPen(glyphs, ntos=lambda v: f"{v:.1f}".rstrip("0").rstrip("."))
    for info, position in zip(buffer.glyph_infos, buffer.glyph_positions):
        at = (scale, 0, 0, -scale, x + position.x_offset * scale, y)
        glyphs[order[info.codepoint]].draw(TransformPen(pen, at))
        x += position.x_advance * scale + track
    return f'<path fill="{fill}" d="{pen.getCommands()}"{attrs}/>'


def centred(text, x, y, size, fill, style="text", track=0.0):
    return write(text, x - width(text, size, style, track) / 2, y, size, fill, style, track)


def logo(x, y, height, t):
    s = height / 22
    return (
        f'<g transform="translate({x} {y}) scale({s:.3f})" fill="none">'
        f'<path d="M8.5 2.5 2 11l6.5 8.5M21.5 2.5 28 11l-6.5 8.5" stroke="{t["ink"]}" stroke-width="2.6"/>'
        f'<path d="m9.6 14.4 4.2-6.8M13 14.4l4.2-6.8M16.4 14.4l4.2-6.8" stroke="{t["veil"]}" stroke-width="2.1"/></g>'
    )


def hexagon(x, y, w, h, point=None):
    p = point if point is not None else h * 0.32
    return f"M{x + p:.1f} {y:.1f}H{x + w - p:.1f}L{x + w:.1f} {y + h / 2:.1f} {x + w - p:.1f} {y + h:.1f}H{x + p:.1f}L{x:.1f} {y + h / 2:.1f}z"


def hatch(name, colour, gap=7, stroke=2.2):
    return (
        f'<pattern id="{name}" width="{gap}" height="{gap}" patternUnits="userSpaceOnUse" patternTransform="rotate(32)">'
        f'<path d="M0 0V{gap}" stroke="{colour}" stroke-width="{stroke}"/></pattern>'
    )


def value_mark(text, x, y, size, t):
    """A real value in a text: hatched and underlined, as in the application."""
    w = width(text, size) + size * 0.3
    return (
        f'<rect x="{x:.1f}" y="{y - size * 0.92:.1f}" width="{w:.1f}" height="{size * 1.2:.1f}" fill="url(#soft)"/>'
        f'<rect x="{x:.1f}" y="{y + size * 0.26:.1f}" width="{w:.1f}" height="{size * 0.09:.1f}" fill="{t["veil"]}"/>'
        + write(text, x + size * 0.15, y, size, t["ink"]),
        w,
    )


def token_width(text, size):
    return width(text, size * 0.8, "token") + size * 1.75


def token_mark(text, x, y, size, t, order):
    w, h = token_width(text, size), size * 1.32
    top = y - size * 1.0
    left = size * 0.95
    return (
        (f'<path d="{hexagon(x, top, w, h)}" fill="url(#soft)" stroke="{t["veilline"]}"/>' if order else "")
        + f'<g class="k k{order}"><path d="{hexagon(x, top, w, h)}" fill="{t["solid"]}"/>'
        f'<svg x="{x:.1f}" y="{top:.1f}" width="{left:.1f}" height="{h:.1f}" viewBox="{x:.1f} {top:.1f} {left:.1f} {h:.1f}">'
        f'<path d="{hexagon(x, top, w, h)}" fill="url(#bright)"/></svg>'
        + write(text, x + size * 1.15, y - size * 0.04, size * 0.8, "#ffffff", "token")
        + "</g>",
        w,
    )


def sentence(parts, x, y, size, line, limit, t, veiled):
    """Lays out text and values, wrapping at spaces. Returns markup and last baseline."""
    out, start, order = [], x, 0
    space = width("a b", size) - width("ab", size)
    for number, part in enumerate(parts):
        if isinstance(part, tuple):
            real, token = part
            w = token_width(token, size) if veiled else width(real, size) + size * 0.3
            if x + w > start + limit:
                x, y = start, y + line
            if veiled:
                order += 1
                markup, w = token_mark(token, x, y, size, t, order)
            else:
                markup, w = value_mark(real, x, y, size, t)
            out.append(markup)
            x += w
            continue
        pieces = part.split(" ")
        for index, word in enumerate(pieces):
            if index:
                x += space
            if not word:
                continue
            w = needed = width(word, size)
            if word == "(":  # never left alone at the end of a line
                real, token = parts[number + 1]
                needed += token_width(token, size) if veiled else width(real, size) + size * 0.3
            if x + needed > start + limit and (word == "(" or len(word) > 1):
                x, y = start, y + line
            out.append(write(word, x, y, size, t["ink"]))
            x += w
    return "".join(out), y


# The second card starts veiled, so a still frame is always right. Now and then
# the tokens leave and the veil falls again, one after the other.
MOTION = """<style>
.k{animation:veil 9s cubic-bezier(.2,.8,.2,1) infinite}
.k2{animation-delay:.16s}.k3{animation-delay:.32s}.k4{animation-delay:.48s}
@keyframes veil{0%,30%{clip-path:inset(0 -2% 0 0)}35%{clip-path:inset(0 -2% 0 100%)}35.01%,42%{clip-path:inset(0 100% 0 0)}52%,100%{clip-path:inset(0 -2% 0 0)}}
@media (prefers-reduced-motion:reduce){.k{animation:none}}
</style>"""


def svg(w, h, title, body, defs="", style=""):
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}" height="{h}" role="img">'
        f"<title>{title}</title>{style}<defs>{defs}</defs>{body}</svg>\n"
    )


HERO = {
    "en": {
        "title": "TokenVeil. Write normally. The AI gets tokens, the real values stay on your server.",
        "head": "Write normally.",
        "sub": ["Names, addresses and secrets stay", "on your server. The AI gets tokens."],
        "you": "You write", "ai": "The AI receives",
        "parts": [("Claire Morel", "PERSON_1"), " (", ("claire.morel@vauban.example", "EMAIL_ADDRESS_1"),
                  ") cannot log in to ", ("10.24.8.31", "IP_INTERNAL_1"), " since her password became ",
                  ("Tulipe!47", "PASSWORD_1"), "."],
    },
    "fr": {
        "title": "TokenVeil. Écrivez normalement. L'IA reçoit des jetons, les vraies valeurs restent sur votre serveur.",
        "head": "Écrivez normalement.",
        "sub": ["Noms, adresses et secrets restent", "sur votre serveur. L'IA reçoit des jetons."],
        "you": "Vous écrivez", "ai": "L'IA reçoit",
        "parts": [("Claire Morel", "PERSON_1"), " (", ("claire.morel@vauban.example", "EMAIL_ADDRESS_1"),
                  ") ne peut plus ouvrir ", ("10.24.8.31", "IP_INTERNAL_1"), " depuis que son mot de passe est ",
                  ("Tulipe!47", "PASSWORD_1"), "."],
    },
}


def hero(lang, theme, compact):
    t, c = THEMES[theme], HERO[lang]
    w = 720 if compact else 1280
    pad = 44 if compact else 72
    head = 58 if compact else 84
    size = 29 if compact else 30
    line = size * 1.75
    defs = hatch("soft", t["mark"], 8, 1.7) + hatch("bright", "#ffffff", 6, 1.5) + hatch("wide", t["mark"], 15, 1.6)
    while width(c["head"], head, "display", -head * 0.02) > w - 2 * pad:
        head -= 1
    body = []
    body.append(logo(pad, pad - 4, 34, t))
    body.append(write("TokenVeil", pad + 60, pad + 23, 28, t["ink"], "display", -0.5))
    y = pad + 34 + head * 1.32
    body.append(write(c["head"], pad - head * 0.04, y, head, t["ink"], "display", -head * 0.02))
    sub = 29 if compact else 28
    if compact:
        for row in c["sub"]:
            y += sub * 1.42
            body.append(write(row, pad, y + 16, sub, t["ink2"]))
        y += 16
    else:
        y += sub * 2.05
        body.append(write(" ".join(c["sub"]), pad, y, sub, t["ink2"]))
    y += 46
    inner = 30 if compact else 40
    for veiled in (False, True):
        label_y = y + inner + 14
        first = label_y + line * 0.98
        text, last = sentence(c["parts"], pad + inner, first, size, line, w - 2 * (pad + inner), t, veiled)
        h = last + inner - 2 - y
        fill, edge = (t["veiled"], t["veilline"]) if veiled else (t["sheet"], t["line"])
        body.append(f'<rect x="{pad}" y="{y:.1f}" width="{w - 2 * pad}" height="{h:.1f}" rx="18" fill="{fill}" stroke="{edge}" stroke-width="1.5"/>')
        body.append(write(c["ai" if veiled else "you"], pad + inner, label_y, 21, t["veil"] if veiled else t["ink3"], "bold"))
        body.append(text)
        y += h + 18
    total = round(y - 18 + pad)
    back = (
        f'<rect width="{w}" height="{total}" rx="28" fill="{t["ground"]}"/>'
        + ("" if compact else f'<path d="{hexagon(w - 270, -110, 400, 290)}" fill="url(#wide)"/>')
    )
    clip = f'<clipPath id="page"><rect width="{w}" height="{total}" rx="28"/></clipPath>'
    return svg(w, total, c["title"], f'<g clip-path="url(#page)">{back}{"".join(body)}</g>', defs + clip, MOTION)


FLOW = {
    "en": {
        "title": "Real values never cross from your network to the AI provider. Only tokens do.",
        "inside": "Your network", "outside": "Outside",
        "people": ["Your team", "Chat, Claude Code, Codex"],
        "us": ["TokenVeil", "Keeps the real values, encrypted"],
        "ai": ["AI provider", "Sees tokens only"],
        "real": "Claire Morel",
    },
    "fr": {
        "title": "Les vraies valeurs ne passent jamais de votre réseau au fournisseur d'IA. Seuls les jetons sortent.",
        "inside": "Votre réseau", "outside": "Extérieur",
        "people": ["Votre équipe", "Chat, Claude Code, Codex"],
        "us": ["TokenVeil", "Garde les vraies valeurs, chiffrées"],
        "ai": ["Fournisseur d'IA", "Ne voit que des jetons"],
        "real": "Claire Morel",
    },
}


def arrows(x, y, length, vertical, t):
    """Two opposite arrows, request and reply."""
    out = []
    for shift, back in ((-11, False), (11, True)):
        a, b = (length, 0) if back else (0, length)
        d = 9 if b > a else -9
        if vertical:
            path = f"M{x + shift} {y + a}V{y + b}m-8 {-d}L{x + shift} {y + b}l8 {-d}"
        else:
            path = f"M{x + a} {y + shift}H{x + b}m{-d} -8L{x + b} {y + shift}l{-d} 8"
        out.append(f'<path d="{path}" fill="none" stroke="{t["ink"]}" stroke-width="2.4"/>')
    return "".join(out)


def flow(lang, theme, compact):
    t, c = THEMES[theme], FLOW[lang]
    defs = hatch("soft", t["mark"], 8, 1.7) + hatch("bright", "#ffffff", 6, 1.5) + hatch("wide", t["mark"], 11, 2.4)

    def card(x, y, w, h, key, veiled=False, ours=False):
        edge = t["ink"] if ours else t["veilline"] if veiled else t["line"]
        name, note = c[key]
        size = 22 if compact else 19
        while width(note, size) > w - 36:
            size -= 0.5
        return (
            f'<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="16" fill="{t["sheet"]}" stroke="{edge}" stroke-width="{2.4 if ours else 1.5}"/>'
            + centred(name, x + w / 2, y + h / 2 - 6, 30 if compact else 27, t["ink"], "display", -0.5)
            + centred(note, x + w / 2, y + h / 2 + 29, size, t["ink2"])
        )

    if compact:
        w, h, x, cw, ch = 720, 850, 80, 560, 140
        body = [
            f'<rect width="{w}" height="545" rx="28" fill="{t["ground"]}"/>',
            f'<rect y="563" width="{w}" height="{h - 563}" rx="28" fill="{t["veiled"]}"/>',
            write(c["inside"], 40, 52, 23, t["ink3"], "bold"),
            write(c["outside"], 40, 613, 23, t["veil"], "bold"),
            card(x, 80, cw, ch, "people"),
            arrows(200, 232, 106, True, t),
            card(x, 350, cw, ch, "us", ours=True),
            arrows(200, 500, 148, True, t),
            card(x, 660, cw, ch, "ai", veiled=True),
            value_mark(c["real"], 250, 296, 29, t)[0],
            token_mark("PERSON_1", 250, 583 - 8, 29, t, 0)[0],
        ]
        return svg(w, h, c["title"], "".join(body), defs)
    w, h, y, ch = 1280, 300, 92, 138
    body = [
        f'<rect width="836" height="{h}" rx="28" fill="{t["ground"]}"/>',
        f'<rect x="852" width="{w - 852}" height="{h}" rx="28" fill="{t["veiled"]}"/>',
        write(c["inside"], 40, 52, 20, t["ink3"], "bold"),
        write(c["outside"], 892, 52, 20, t["veil"], "bold"),
        card(40, y, 270, ch, "people"),
        card(480, y, 316, ch, "us", ours=True),
        card(970, y, 270, ch, "ai", veiled=True),
        arrows(322, y + ch / 2, 146, False, t),
        arrows(808, y + ch / 2, 150, False, t),
    ]
    real = width(c["real"], 22) + 6.6
    body.append(value_mark(c["real"], 395 - real / 2, y + ch / 2 - 34, 22, t)[0])
    coded = token_width("PERSON_1", 22)
    body.append(token_mark("PERSON_1", 883 - coded / 2, y + ch / 2 - 34, 22, t, 0)[0])
    return svg(w, h, c["title"], "".join(body), defs)


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    for lang in HERO:
        for theme in THEMES:
            for name, compact in (("", False), ("-small", True)):
                (OUT / f"hero-{lang}-{theme}{name}.svg").write_text(hero(lang, theme, compact))
                (OUT / f"flow-{lang}-{theme}{name}.svg").write_text(flow(lang, theme, compact))


main()
