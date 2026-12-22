#!/usr/bin/env python3
"""Runs the engine on the corpus and fails if a count goes over its ceiling.

    cargo build --release -p tv-engine --example detect
    python3 tools/corpus/gate.py --detect target/release/examples/detect --models MODELS

Counts are values: a value left readable (leaked) or a harmless value masked
(over_redacted), as judged by tools/corpus/judge.py. The ceilings are in
tools/corpus/thresholds.json. A split that passes with room to spare is
reported, so that its ceiling can be lowered.
"""
import argparse
import json
import pathlib
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))

from tools.corpus.build import load  # noqa: E402
from tools.corpus.judge import judge, summary  # noqa: E402
from tools.corpus.model import to_json  # noqa: E402

COUNTS = ("leaked", "over_redacted", "broken_roundtrips")


def measure(split: str, detect: pathlib.Path, models: pathlib.Path, work: pathlib.Path) -> dict:
    cases = load(split)
    cases_file = work / f"{split}.jsonl"
    cases_file.write_text("".join(to_json(c) + "\n" for c in cases), "utf-8")
    with cases_file.open("rb") as stdin:
        done = subprocess.run([str(detect), str(models)], stdin=stdin, capture_output=True, check=False)
    if done.returncode != 0:
        sys.exit(f"{split}: the engine failed ({done.returncode}): {done.stderr.decode()[-500:]}")
    results = {r["id"]: r for r in map(json.loads, done.stdout.decode("utf-8").splitlines())}
    missing = {c.id for c in cases} - results.keys()
    if missing:
        sys.exit(f"{split}: {len(missing)} cases have no result")
    verdicts = [judge(c, results[c.id]["output"], results[c.id]["mapping"]) for c in cases]
    return summary(verdicts, by_category=False)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--detect", type=pathlib.Path, required=True, help="the detect example of tv-engine")
    parser.add_argument("--models", type=pathlib.Path, required=True, help="directory filled by tools/models/fetch.sh")
    parser.add_argument("--thresholds", type=pathlib.Path, default=pathlib.Path(__file__).with_name("thresholds.json"))
    parser.add_argument("--report", type=pathlib.Path, help="write the measures and the failures here, as JSON")
    args = parser.parse_args()

    ceilings = json.loads(args.thresholds.read_text("utf-8"))
    failures, lowerable, report = [], [], {}
    with tempfile.TemporaryDirectory() as tmp:
        for split in (name for name in ceilings if isinstance(ceilings[name], dict)):
            measured = measure(split, args.detect, args.models, pathlib.Path(tmp))
            report[split] = measured
            line = [f"{split:8}"]
            for count in COUNTS:
                value, ceiling = measured[count], ceilings[split][count]
                total = {"leaked": "sensitive", "over_redacted": "safe"}.get(count)
                line.append(f"{count} {value}" + (f"/{measured[total]}" if total else "") + f" (max {ceiling})")
                if value > ceiling:
                    failures.append(f"{split}: {count} is {value}, above the ceiling of {ceiling}")
                elif value < ceiling:
                    lowerable.append(f"{split}: {count} is {value}, the ceiling can go down from {ceiling}")
            print("  ".join(line), flush=True)
    for message in lowerable:
        print(f"note: {message}")
    for message in failures:
        print(f"FAIL: {message}")
    if args.report:
        args.report.write_text(json.dumps({"measured": report, "failures": failures}, indent=2) + "\n", "utf-8")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
