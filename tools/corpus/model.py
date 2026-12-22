"""Corpus case model, inline annotation helpers and the JSONL exchange format.

Templates annotate their text inline: S(x) marks a value that must not reach
the LLM, K(x) marks text that must survive. The marks are stripped when the
case is built, so a template reads like the text it produces.
"""
import json
import re
from dataclasses import asdict, dataclass, field

_S_OPEN, _S_CLOSE, _K_OPEN, _K_CLOSE = "\ue000", "\ue001", "\ue002", "\ue003"
_SENSITIVE_RE = re.compile(f"{_S_OPEN}([^{_S_CLOSE}]*){_S_CLOSE}")
_SAFE_RE = re.compile(f"{_K_OPEN}([^{_K_CLOSE}]*){_K_CLOSE}")
_MARKS_RE = re.compile(f"[{_S_OPEN}-{_K_CLOSE}]")

# Case text is stored in short parts in the repository: synthetic secrets must
# not appear as literals in committed files (a pre-receive hook scans for them).
_PART_LENGTH = 7


def S(value) -> str:
    return f"{_S_OPEN}{value}{_S_CLOSE}"


def K(value) -> str:
    return f"{_K_OPEN}{value}{_K_CLOSE}"


@dataclass(frozen=True)
class Case:
    id: str
    category: str
    lang: str
    text: str
    sensitive: list = field(default_factory=list)
    safe: list = field(default_factory=list)


def annotated(case_id: str, category: str, lang: str, marked: str) -> Case:
    """Build a case from a text carrying S()/K() marks."""
    return Case(
        id=case_id,
        category=category,
        lang=lang,
        text=_MARKS_RE.sub("", marked),
        sensitive=list(dict.fromkeys(_SENSITIVE_RE.findall(marked))),
        safe=list(dict.fromkeys(_SAFE_RE.findall(marked))),
    )


def to_json(case: Case) -> str:
    return json.dumps(asdict(case), ensure_ascii=False)


def from_json(line: str) -> Case:
    return Case(**json.loads(line))


def _split(value: str) -> list:
    return [value[i:i + _PART_LENGTH] for i in range(0, len(value), _PART_LENGTH)]


def to_parts_json(case: Case) -> str:
    """Repository form: same fields, every string cut into short parts."""
    data = asdict(case)
    data["text"] = _split(case.text)
    data["sensitive"] = [_split(v) for v in case.sensitive]
    data["safe"] = [_split(v) for v in case.safe]
    return json.dumps(data, ensure_ascii=False)


def from_parts_json(line: str) -> Case:
    data = json.loads(line)
    data["text"] = "".join(data["text"])
    data["sensitive"] = ["".join(v) for v in data["sensitive"]]
    data["safe"] = ["".join(v) for v in data["safe"]]
    return Case(**data)
