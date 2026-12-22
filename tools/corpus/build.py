#!/usr/bin/env python3
"""Build, export and judge the corpus.

    python tools/corpus/build.py export --out DIR
        writes one file per split (tuned, attacks, heldout, found), one case per line:
        {"id", "category", "lang", "text", "sensitive": [...], "safe": [...]}

    python tools/corpus/build.py judge --cases tuned.jsonl --results results.jsonl
        judges any engine from its outputs, one result per line:
        {"id", "output", "mapping": {"<TOKEN_1>": "original text", ...}}

The export is deterministic: the same commit always writes the same bytes.
"""
import argparse
import json
import pathlib
import random
import sys
import zlib

ROOT = pathlib.Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))

from tools.corpus import attacks, heldout, tune  # noqa: E402
from tools.corpus.judge import describe, judge, summary  # noqa: E402
from tools.corpus.model import annotated, from_json, from_parts_json, to_json  # noqa: E402
from tools.corpus.values import Values  # noqa: E402

FOUND_PATH = pathlib.Path(__file__).with_name("found.jsonl")
ROUNDS = {"tuned": 4, "attacks": 2, "heldout": 4}
SPLITS = ("tuned", "attacks", "heldout", "found")


def _generate(split: str, categories, pools: dict) -> list:
    cases = []
    for category in categories:
        name = category.__name__
        # One generator per category: adding a template to one category leaves
        # the cases of every other category unchanged.
        values = Values(random.Random(zlib.crc32(f"{split}/{name}".encode())), **pools)
        for round_index in range(ROUNDS[split]):
            for index, (lang, marked) in enumerate(category(values)):
                cases.append(annotated(f"{split}/{name}/{index:02d}.{round_index}", name, lang, marked))
    return cases


def load(split: str) -> list:
    if split == "tuned":
        return _generate(split, tune.CATEGORIES, {})
    if split == "attacks":
        return _generate(split, attacks.CATEGORIES, attacks.POOLS)
    if split == "heldout":
        return _generate(split, heldout.CATEGORIES, heldout.POOLS)
    if not FOUND_PATH.exists():
        return []
    return [from_parts_json(line) for line in FOUND_PATH.read_text("utf-8").splitlines() if line.strip()]


def _export(out: pathlib.Path) -> None:
    out.mkdir(parents=True, exist_ok=True)
    for split in SPLITS:
        cases = load(split)
        (out / f"{split}.jsonl").write_text("".join(to_json(c) + "\n" for c in cases), "utf-8")
        print(f"{split}: {len(cases)} cases")


def _judge_files(cases_path: pathlib.Path, results_path: pathlib.Path, details: int) -> int:
    cases = {c.id: c for c in map(from_json, cases_path.read_text("utf-8").splitlines())}
    results = {r["id"]: r for r in map(json.loads, results_path.read_text("utf-8").splitlines())}
    missing = cases.keys() - results.keys()
    if missing:
        print(f"{len(missing)} cases have no result", file=sys.stderr)
        return 2
    verdicts = [judge(case, results[case_id]["output"], results[case_id]["mapping"]) for case_id, case in cases.items()]
    closed = any(case_id.startswith("heldout/") for case_id in cases)
    print(json.dumps(summary(verdicts, by_category=not closed), indent=2))
    if details and closed:
        print("no details for the held-out split: reading them would make it a tuned one", file=sys.stderr)
    for verdict in [] if closed else [v for v in verdicts if v.failed][:details]:
        print(describe(verdict))
    return 1 if any(v.leaked for v in verdicts) else 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="command", required=True)
    export = commands.add_parser("export")
    export.add_argument("--out", type=pathlib.Path, required=True)
    judge_cmd = commands.add_parser("judge")
    judge_cmd.add_argument("--cases", type=pathlib.Path, required=True)
    judge_cmd.add_argument("--results", type=pathlib.Path, required=True)
    judge_cmd.add_argument("--details", type=int, default=0, help="print that many failing cases")
    args = parser.parse_args()
    if args.command == "export":
        _export(args.out)
        return 0
    return _judge_files(args.cases, args.results, args.details)


if __name__ == "__main__":
    sys.exit(main())
