#!/usr/bin/env python3
"""Measures what the engine masks in real public texts, where nothing is private.

    python3 tools/corpus/public.py export --out public.jsonl [--part read|unread] [--web DIR]
    detect MODELS < public.jsonl > public.res
    python3 tools/corpus/public.py count --cases public.jsonl --results public.res [--show]

The texts are manuals, documentation and source code that a Debian or Ubuntu
machine, the cargo registry and npm hold. Only their list is kept here, in
public.tsv, with the licence of each. Authors, contacts and copyrights are cut
out, so nearly every value that is masked is masked for nothing.

The list has two parts. `read` is for finding causes. `unread` is only counted:
`count` refuses to show it.
"""
import argparse
import collections
import glob
import gzip
import html
import json
import os
import pathlib
import re
import subprocess
import sys

LIST = pathlib.Path(__file__).with_name("public.tsv")
# Longest excerpt taken from one file, in characters.
EXCERPT = 6500
SKIPPED_LINE = re.compile(
    r"[\w.+-]+@[\w-]+\.\w|copyright|©|\(c\) ?\d{4}|\bauth?(?:or|eur)s?\b|written by|écrit par|maintain|contribut|thanks|merci|"
    r"translat|traduc|traduit|remerci|credit|sponsor|signed-off|reported by|patch from|patch by", re.I)
SKIPPED_SECTION = re.compile(
    r"^\W*(?:AUTHORS?|AUTEURS?|COPYRIGHT|TRADUCTION|TRADUCTEURS?|REPORTING BUGS|SIGNALEMENT|HISTORY|HISTORIQUE|"
    r"LICENSE|LICENCE|ACKNOWLEDG\w+|CONTRIBUTORS?|COLOPHON|BUGS|BOGUES|CREDITS?)\b", re.I)
HEADING = re.compile(r"^(?:#+ .*|[A-ZÀ-Ü][A-ZÀ-Ü' ()-]{2,60})$")


def _raw(path: str) -> str:
    if "/share/man/" in path:
        env = {**os.environ, "MANWIDTH": "100", "LC_ALL": "C.UTF-8", "MAN_KEEP_FORMATTING": ""}
        page = subprocess.run(["man", "-l", path], capture_output=True, env=env, check=True).stdout
        return subprocess.run(["col", "-bx"], input=page, capture_output=True, env=env, check=True).stdout.decode()
    data = pathlib.Path(path).read_bytes()
    text = (gzip.decompress(data) if path.endswith(".gz") else data).decode("utf-8", "replace")
    if path.removesuffix(".gz").endswith((".html", ".page")):
        text = re.sub(r"(?s)<(script|style|head|info|credit)\b.*?</\1>", "", text)
        text = re.sub(r"</(?:p|li|h\d|tr|pre|title|item|section)>", "\n", text)
        text = html.unescape(re.sub(r"(?s)<[^>]+>", "", text))
        text = re.sub(r"[ \t]+", " ", text)
    return text


def _clean(text: str) -> str:
    kept, skipping = [], False
    for line in text.splitlines():
        if HEADING.match(line):
            skipping = bool(SKIPPED_SECTION.match(line))
        if not skipping and not SKIPPED_LINE.search(line):
            kept.append(line.rstrip())
    text = re.sub(r"\n{3,}", "\n\n", "\n".join(kept)).strip()
    if len(text) > EXCERPT:
        # From the first third: openings are all alike.
        start = text.find("\n", min(len(text) // 3, len(text) - EXCERPT)) + 1
        text = text[start:start + EXCERPT].rsplit("\n", 1)[0]
    return text


def entries() -> list:
    lines = LIST.read_text("utf-8").splitlines()
    return [dict(zip(("part", "kind", "lang", "licence", "path"), line.split("\t")))
            for line in lines if line and not line.startswith("#")]


def export(out: pathlib.Path, part: str, web: pathlib.Path) -> None:
    missing = size = written = 0
    with out.open("w", encoding="utf-8") as sink:
        for entry in entries():
            if part and entry["part"] != part:
                continue
            # A star stands for the hash of the registry and the versions.
            found = sorted(glob.glob(os.path.expanduser(re.sub(r"^web(?=/)", str(web), entry["path"]))))
            if not found:
                missing += 1
                continue
            text = _clean(_raw(found[0]))
            size, written = size + len(text.encode()), written + 1
            name = f"{entry['part']}/{entry['kind']}/{entry['lang']}/{pathlib.Path(found[0]).name}"
            sink.write(json.dumps({"id": f"{name}#{written}", "text": text}, ensure_ascii=False) + "\n")
    print(f"{written} texts, {size // 1000} KB, {missing} files absent")


def count(cases: pathlib.Path, results: pathlib.Path, show: bool) -> None:
    found = {r["id"]: r for r in map(json.loads, results.read_text("utf-8").splitlines())}
    words, values = collections.Counter(), collections.defaultdict(collections.Counter)
    for case in map(json.loads, cases.read_text("utf-8").splitlines()):
        part, kind, lang, _ = case["id"].split("/", 3)
        groups = [part, f"{part} {kind}", f"{part} {lang}"]
        for group in groups:
            words[group] += len(case["text"].split())
        raw = case["text"].encode()
        for start, end, entity in _merged(found[case["id"]]["spans"]):
            for group in groups:
                values[group][entity] += 1
            if show and part != "unread":
                before = raw[max(0, start - 50):start].decode("utf-8", "ignore")
                after = raw[end:end + 35].decode("utf-8", "ignore")
                line = f"{before}[[{raw[start:end].decode('utf-8', 'ignore')}]]{after}"
                print(entity, case["id"][5:40], "|", line.replace("\n", "/"))
    for group in sorted(words):
        total = sum(values[group].values())
        detail = ", ".join(f"{name} {n}" for name, n in values[group].most_common())
        print(f"{group:14} {1000 * total / words[group]:5.2f} per 1000 words ({total} in {words[group]}): {detail}")


def _merged(spans: list) -> list:
    merged = []
    for start, end, entity, _ in sorted(spans):
        if merged and start < merged[-1][1]:
            merged[-1][1] = max(merged[-1][1], end)
        else:
            merged.append([start, end, entity])
    return merged


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="command", required=True)
    command = commands.add_parser("export")
    command.add_argument("--out", type=pathlib.Path, required=True)
    command.add_argument("--part", choices=("read", "unread"))
    command.add_argument("--web", type=pathlib.Path, default=LIST.parents[2] / "web", help="where npm installed")
    command = commands.add_parser("count")
    command.add_argument("--cases", type=pathlib.Path, required=True)
    command.add_argument("--results", type=pathlib.Path, required=True)
    command.add_argument("--show", action="store_true", help="print each value of the `read` part with its context")
    args = parser.parse_args()
    if args.command == "export":
        export(args.out, args.part, args.web)
    else:
        count(args.cases, args.results, args.show)
    return 0


if __name__ == "__main__":
    sys.exit(main())
