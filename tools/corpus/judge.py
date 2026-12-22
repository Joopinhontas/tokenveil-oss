"""Engine-agnostic verdicts: what leaked, what was redacted for nothing.

An engine is judged on two things only: the anonymised text and the mapping
from each token to the text it replaced. Any engine, in any language, can be
judged by exactly the same rules (see `build.py judge`).
"""
from collections import Counter
from dataclasses import dataclass, field

from tools.corpus.model import Case

# A leak is a run of this many consecutive letters or digits of a sensitive
# value left in clear, so a value that is only half masked still counts.
MIN_CLEAR_RUN = 3


@dataclass
class Verdict:
    case: Case
    output: str
    leaked: list = field(default_factory=list)
    over_redacted: list = field(default_factory=list)
    roundtrip_ok: bool = True

    @property
    def failed(self) -> bool:
        return bool(self.leaked or self.over_redacted) or not self.roundtrip_ok


def restore(output: str, mapping: dict) -> tuple:
    """Rebuild the original text and flag each character that was in clear."""
    parts, clear, cursor = [], [], 0
    while cursor < len(output):
        end = output.find(">", cursor) if output[cursor] == "<" else -1
        token = output[cursor:end + 1] if end != -1 else ""
        if token in mapping:
            parts.append(mapping[token])
            clear.extend([False] * len(mapping[token]))
            cursor = end + 1
        else:
            parts.append(output[cursor])
            clear.append(True)
            cursor += 1
    return "".join(parts), clear


def _longest_clear_run(text: str, clear: list, start: int, end: int) -> int:
    longest = run = 0
    for index in range(start, end):
        if text[index].isalnum():
            run = run + 1 if clear[index] else 0
            longest = max(longest, run)
    return longest


def _is_leaked(value: str, text: str, clear: list) -> bool:
    threshold = min(MIN_CLEAR_RUN, sum(c.isalnum() for c in value)) or 1
    start = text.find(value)
    while start != -1:
        if _longest_clear_run(text, clear, start, start + len(value)) >= threshold:
            return True
        start = text.find(value, start + 1)
    return False


def judge(case: Case, output: str, mapping: dict) -> Verdict:
    verdict = Verdict(case=case, output=output)
    restored, clear = restore(output, mapping)
    verdict.roundtrip_ok = restored == case.text
    clear_text = "".join(c if visible else "\0" for c, visible in zip(restored, clear))
    for value in case.sensitive:
        # If the mapping does not give the text back, positions mean nothing:
        # fall back to looking for the value itself.
        leaked = _is_leaked(value, restored, clear) if verdict.roundtrip_ok else value in output
        if leaked:
            verdict.leaked.append(value)
    verdict.over_redacted = [value for value in case.safe if value not in clear_text]
    return verdict


def summary(verdicts: list, by_category: bool) -> dict:
    """Counts are values, not cases: one text can leak several of them."""
    report = {
        "cases": len(verdicts),
        "leaked": sum(len(v.leaked) for v in verdicts),
        "sensitive": sum(len(v.case.sensitive) for v in verdicts),
        "over_redacted": sum(len(v.over_redacted) for v in verdicts),
        "safe": sum(len(v.case.safe) for v in verdicts),
        "broken_roundtrips": sum(not v.roundtrip_ok for v in verdicts),
    }
    if by_category:
        for name in ("leaked", "over_redacted"):
            counts = Counter()
            for verdict in verdicts:
                counts[verdict.case.category] += len(getattr(verdict, name))
            report[f"{name}_by_category"] = {k: n for k, n in counts.most_common() if n}
    return report


def describe(verdict: Verdict) -> str:
    return (f"\n{verdict.case.id}  leaked={verdict.leaked} over={verdict.over_redacted} roundtrip={verdict.roundtrip_ok}\n"
            f"  in : {verdict.case.text!r}\n  out: {verdict.output!r}")
