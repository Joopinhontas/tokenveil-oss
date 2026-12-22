#!/usr/bin/env python3
"""Builds `technical.txt`, the words that programs and their manuals are made of.

    python3 tools/models/technical/build.py --web DIR_OF_NODE_MODULES

The engine masks a name such as `billing-kowalik-02` when one of its pieces is
explained by nothing. This list explains the pieces that come from software:
`kubelet`, `argv`, `nginx`. It is counted, not chosen: a word is kept when
enough unrelated packages of this machine write it (cargo registry, npm,
Python, manuals, documentation), whatever their authors are called.

Writes crates/tv-engine/src/technical.txt, and public-domains.txt: the sites that
two unrelated packages or more link to.

Line `word` is seen in a few packages. Line `+word` is seen in many: those are
the words of every program (`config`, `worker`, `prod`), which name no project.

A list of words is a fact about these packages and contains no text of theirs.
The packages of the `unread` part of tools/corpus/public.tsv are left out, so
that this part still measures something.
"""
import argparse
import collections
import glob
import gzip
import os
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parents[3]
SRC = ROOT / "crates/tv-engine/src"
PIECE = re.compile(r"[A-Z]+(?![a-z])|[A-Z]?[a-z]+")
ENDINGS = (".rs", ".md", ".toml", ".js", ".mjs", ".cjs", ".ts", ".json", ".py", ".pm", ".sh", ".c", ".h", ".conf", ".service",
           ".yml", ".yaml", ".html", ".txt", ".rst", ".gz", ".sql", ".css", ".svelte")
LINK = re.compile(r"https?://(?:[\w-]+\.)*?([\w-]+\.(?:(?:co|com|org|net|gov|ac|edu)\.[a-z]{2}|[a-z]{2,12}))(?![\w.-])")
# Bytes read of one package, so that a large one is not read for minutes.
BUDGET = 1_500_000
FEW, MANY, NAME = 4, 60, 25


def packages(web: pathlib.Path):
    home = pathlib.Path.home()
    roots = [*glob.glob(str(home / ".cargo/registry/src/*/*")), *glob.glob(str(web / "[!@.]*")), *glob.glob(str(web / "@*/*")),
             *glob.glob("/usr/lib/python3/dist-packages/*"), *glob.glob("/usr/share/doc/*"), *glob.glob("/usr/share/perl5/*"),
             *glob.glob("/usr/lib/python3.*/*")]
    for root in roots:
        yield root, [root]
    # One manual or unit is one package.
    for path in [*glob.glob("/usr/share/man/man[1-8]/*.gz"), *glob.glob("/usr/lib/systemd/system/*"),
                 *glob.glob("/usr/share/bash-completion/completions/*")]:
        yield path, [path]


def unread() -> set:
    paths = set()
    for line in (ROOT / "tools/corpus/public.tsv").read_text("utf-8").splitlines():
        if line.startswith("unread"):
            paths.add(line.split("\t")[4])
    return paths


def files(root: str):
    if os.path.isfile(root):
        yield root
        return
    for folder, names, found in os.walk(root):
        names[:] = [n for n in names if n not in ("node_modules", "locale", "locales", "i18n", "testdata", "fixtures", "copyright")]
        for name in found:
            if name.endswith(ENDINGS) and not re.search(r"(?i)copyright|authors|contributors|changelog|credits|thanks", name):
                yield os.path.join(folder, name)


def words_of(root: str) -> tuple:
    words, sites, left = set(), set(), BUDGET
    for path in files(root):
        try:
            data = pathlib.Path(path).read_bytes()
            data = gzip.decompress(data) if path.endswith(".gz") else data
        except (OSError, EOFError, ValueError):
            continue
        if b"\0" in data[:1000] or max(map(len, data[:200_000].split(b"\n")), default=0) > 5000:
            continue
        for line in data[:left].decode("utf-8", "ignore").splitlines():
            sites.update(site.lower() for site in LINK.findall(line))
            # Names of people stand next to addresses and copyrights.
            if not re.search(r"@[\w-]+\.|(?i:copyright|author|\(c\))", line):
                for piece in PIECE.findall(line):
                    # A capital may be the one of a name.
                    if 2 <= len(piece) <= 20 and (piece.islower() or piece.isupper()):
                        words.add(piece.lower())
        left -= len(data)
        if left <= 0:
            break
    return words, sites


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--web", type=pathlib.Path, required=True)
    args = parser.parse_args()
    skipped, counts, sites, total = unread(), collections.Counter(), collections.Counter(), 0
    for root, paths in packages(args.web):
        base = re.sub(r"^.*/(?:node_modules|registry/src/[^/]+|dist-packages|share/doc|man/man\d|perl5|python3\.\d+)/", "", root)
        if any(f"/{base}/" in path + "/" for path in skipped):
            continue
        total += 1
        for path in paths:
            words, linked = words_of(path)
            counts.update(words)
            sites.update(linked)
    names = set((SRC / "names-given.txt").read_text().split()) | set((SRC / "names-family.txt").read_text("utf-8").split())
    ordinary = set((SRC / "words.txt").read_text("utf-8").split())
    kept = []
    for word, count in sorted(counts.items()):
        if count >= MANY:
            kept.append("+" + word)
        elif count >= (NAME if word in names else FEW) and word not in ordinary:
            kept.append(word)
    public = sorted(site for site, count in sites.items() if count >= 2)
    (SRC / "technical.txt").write_text("\n".join(kept) + "\n", "utf-8")
    (SRC / "public-domains.txt").write_text("\n".join(public) + "\n", "utf-8")
    print(f"{total} packages, {len(counts)} words, {len(kept)} kept, {len(public)} sites")
    return 0


if __name__ == "__main__":
    sys.exit(main())
