"""Anthropic Messages API: request parsing, streamed and plain replies."""

import hashlib
import json
import re
import uuid

from conversation import Call, Conversation, Text, Thinking
from scripts import chunks


class Rejected(Exception):
    """The request would be refused by the real API with a 400."""


def signature(text):
    """The real signature is opaque; what matters is that any change to the text is caught."""
    return "mock-" + hashlib.sha256(text.encode()).hexdigest()


def _text(content):
    if isinstance(content, str):
        return content
    if isinstance(content, dict):
        content = [content]
    return "\n".join(
        _text(block.get("content", "")) if block.get("type") == "tool_result" else str(block.get("text", ""))
        for block in content or []
    )


def _without_reminders(text):
    """Claude Code injects reminders as user messages of their own: they are not prompts."""
    return re.sub(r"<system-reminder>.*?</system-reminder>", "", text, flags=re.DOTALL).strip()


def parse(body):
    conversation = Conversation(model=body.get("model", ""))
    conversation.tools = [tool.get("name") for tool in body.get("tools", [])]
    everything = [_text(body.get("system", ""))]
    known_calls, answered = set(), set()
    for message in body.get("messages", []):
        content = message["content"]
        blocks = [{"type": "text", "text": content}] if isinstance(content, str) else content
        everything.append(_text(blocks))
        if message["role"] == "assistant":
            for block in blocks:
                if block["type"] == "tool_use":
                    if not isinstance(block["input"], dict):
                        raise Rejected("tool_use.input is not an object")
                    known_calls.add(block["id"])
                if block["type"] == "thinking" and block.get("signature") != signature(block["thinking"]):
                    raise Rejected("thinking block was modified: its signature does not match")
            continue
        results = [block for block in blocks if block["type"] == "tool_result"]
        for block in results:
            if block["tool_use_id"] not in known_calls:
                raise Rejected(f"tool_result without tool_use: {block['tool_use_id']}")
            answered.add(block["tool_use_id"])
        if results:
            conversation.results.append([_text(block.get("content", "")) for block in results])
        elif message["role"] == "user" and (prompt := _without_reminders(_text(blocks))):
            conversation.prompt = prompt
            conversation.results = []
    if known_calls - answered:
        raise Rejected("tool_use without tool_result")
    conversation.everything = "\n".join(everything)
    return conversation


def _blocks(reply):
    for block in reply.blocks:
        if isinstance(block, Text):
            yield {"type": "text", "text": block.text}
        elif isinstance(block, Thinking):
            yield {"type": "thinking", "thinking": block.text, "signature": signature(block.text)}
        elif isinstance(block, Call):
            yield {"type": "tool_use", "id": f"toolu_{uuid.uuid4().hex[:24]}", "name": block.name, "input": block.args}


def _message(body, reply):
    blocks = list(_blocks(reply))
    prompt_tokens = reply.input_tokens or len(json.dumps(body)) // 4
    return {
        "id": f"msg_{uuid.uuid4().hex[:24]}",
        "type": "message",
        "role": "assistant",
        "model": body.get("model"),
        "content": blocks,
        "stop_reason": "tool_use" if any(b["type"] == "tool_use" for b in blocks) else "end_turn",
        "stop_sequence": None,
        "usage": {
            "input_tokens": prompt_tokens,
            "cache_creation_input_tokens": 0,
            "cache_read_input_tokens": 0,
            "output_tokens": 20,
        },
    }


def plain(body, reply):
    return _message(body, reply)


def stream(body, reply):
    """Yield (event name, payload) pairs. Text is cut into small pieces, so tokens get split."""
    message = _message(body, reply)
    start = {**message, "content": [], "stop_reason": None}
    yield "message_start", {"type": "message_start", "message": start}
    yield "ping", {"type": "ping"}
    for index, block in enumerate(message["content"]):
        kind = block["type"]
        if kind == "text":
            opening = {"type": "text", "text": ""}
            deltas = [{"type": "text_delta", "text": part} for part in chunks(block["text"])]
        elif kind == "thinking":
            opening = {"type": "thinking", "thinking": "", "signature": ""}
            deltas = [{"type": "thinking_delta", "thinking": part} for part in chunks(block["thinking"])]
            deltas.append({"type": "signature_delta", "signature": block["signature"]})
        else:
            opening = {**block, "input": {}}
            deltas = [{"type": "input_json_delta", "partial_json": ""}]
            deltas += [{"type": "input_json_delta", "partial_json": part} for part in chunks(json.dumps(block["input"]))]
        yield "content_block_start", {"type": "content_block_start", "index": index, "content_block": opening}
        for delta in deltas:
            yield "content_block_delta", {"type": "content_block_delta", "index": index, "delta": delta}
        yield "content_block_stop", {"type": "content_block_stop", "index": index}
    yield "message_delta", {
        "type": "message_delta",
        "delta": {"stop_reason": message["stop_reason"], "stop_sequence": None},
        "usage": message["usage"],
    }
    yield "message_stop", {"type": "message_stop"}


def count_tokens(body):
    return {"input_tokens": len(json.dumps(body)) // 4}


def models():
    names = ["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-4-5-20251001"]
    data = [{"type": "model", "id": n, "display_name": n, "created_at": "2026-01-01T00:00:00Z"} for n in names]
    return {"data": data, "has_more": False, "first_id": names[0], "last_id": names[-1]}


def error(message):
    return {"type": "error", "error": {"type": "invalid_request_error", "message": message}}
