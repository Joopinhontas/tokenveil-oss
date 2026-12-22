"""OpenAI Responses API: request parsing and event stream, shared by SSE and WebSocket."""

import base64
import hashlib
import json
import re
import time
import uuid

from conversation import Call, Conversation, Text, Thinking
from scripts import chunks


class Rejected(Exception):
    """The request would be refused by the real API with a 400."""


def sealed(text):
    """Stands for the opaque `encrypted_content` of a reasoning item."""
    return "mock-" + hashlib.sha256(text.encode()).hexdigest()


def seal_summary(text):
    """A compaction item is opaque for everyone but the provider, which reads it back later."""
    return base64.urlsafe_b64encode(text.encode()).decode()


def wants_compaction(body):
    items = body.get("input")
    return isinstance(items, list) and bool(items) and items[-1].get("type") == "compaction_trigger"


def _text(content):
    if isinstance(content, str):
        return content
    return "\n".join(str(part.get("text", "")) for part in content or [])


def _without_notices(text):
    """Codex injects subagent notices as user messages: they are not prompts."""
    return re.sub(r"<subagent_notification>.*?</subagent_notification>", "", text, flags=re.DOTALL).strip()


def parse(body):
    conversation = Conversation(model=body.get("model", ""))
    items = body.get("input", [])
    if isinstance(items, str):
        items = [{"type": "message", "role": "user", "content": items}]
    # Codex 0.163 and later list their tools in an item of the conversation.
    listed = [tool for item in items if item.get("type") == "additional_tools" for tool in item["tools"]]
    conversation.tools = [tool.get("name") or tool.get("type") for tool in [*body.get("tools", []), *listed]]
    everything = [body.get("instructions") or ""]
    calls, pending = set(), []
    for item in items:
        kind = item.get("type", "message")
        if kind in ("function_call_output", "custom_tool_call_output", "tool_search_output"):
            if item["call_id"] not in calls:
                raise Rejected(f"output without call: {item['call_id']}")
            output = json.dumps(item["tools"]) if kind == "tool_search_output" else _text(item["output"])
            pending.append(output)
            everything.append(output)
            continue
        if pending:
            conversation.results.append(pending)
            pending = []
        if kind == "agent_message":
            parts = [part.get("text") or part.get("encrypted_content") or "" for part in item["content"]]
            everything += parts
            if "NEW_TASK" in parts[0]:  # The prompt of a subagent, with Codex 0.163 and later.
                conversation.prompt, conversation.results = "\n".join(parts), []
        elif kind == "function_call":
            if not isinstance(json.loads(item["arguments"]), dict):
                raise Rejected("function_call.arguments is not an object")
            calls.add(item["call_id"])
            everything.append(item["arguments"])
        elif kind == "custom_tool_call":
            calls.add(item["call_id"])
            everything.append(item["input"])
        elif kind == "tool_search_call":
            calls.add(item["call_id"])
        elif kind == "message":
            text = _text(item["content"])
            everything.append(text)
            if item["role"] == "user" and (prompt := _without_notices(text)):
                conversation.prompt = prompt
                conversation.results = []
        elif kind == "compaction":
            everything.append(base64.urlsafe_b64decode(item["encrypted_content"]).decode())
        elif kind == "reasoning":
            summary = "\n".join(part["text"] for part in item.get("summary", []))
            if item.get("encrypted_content") != sealed(summary):
                raise Rejected("reasoning item was modified")
    if pending:
        conversation.results.append(pending)
    if wants_compaction(body):
        conversation.prompt = "Write a summary."
    conversation.everything = "\n".join(everything)
    return conversation


def _items(reply):
    for block in reply.blocks:
        if isinstance(block, Text):
            part = {"type": "output_text", "text": block.text, "annotations": []}
            yield {"type": "message", "id": f"msg_{uuid.uuid4().hex}", "status": "completed", "role": "assistant", "content": [part]}
        elif isinstance(block, Thinking):
            summary = [{"type": "summary_text", "text": block.text}]
            yield {"type": "reasoning", "id": f"rs_{uuid.uuid4().hex}", "summary": summary, "encrypted_content": sealed(block.text)}
        elif isinstance(block, Call):
            base = {"call_id": f"call_{uuid.uuid4().hex[:24]}", "name": block.name, "status": "completed"}
            if block.namespace:
                base["namespace"] = block.namespace
            if block.name == "tool_search":
                base = {"call_id": base["call_id"], "status": "completed", "execution": "client"}
                yield {"type": "tool_search_call", "id": f"tsc_{uuid.uuid4().hex}", **base, "arguments": block.args}
            elif isinstance(block.args, str):
                yield {"type": "custom_tool_call", "id": f"ctc_{uuid.uuid4().hex}", **base, "input": block.args}
            else:
                yield {"type": "function_call", "id": f"fc_{uuid.uuid4().hex}", **base, "arguments": json.dumps(block.args)}


def response(body, reply):
    output = list(_items(reply))
    if wants_compaction(body):
        text = reply.blocks[0].text
        output = [{"type": "compaction", "id": f"cmp_{uuid.uuid4().hex}", "encrypted_content": seal_summary(text)}]
    prompt_tokens = reply.input_tokens or len(json.dumps(body)) // 4
    return {
        "id": f"resp_{uuid.uuid4().hex}",
        "object": "response",
        "created_at": int(time.time()),
        "status": "completed",
        "model": body.get("model"),
        "output": output,
        "usage": {
            "input_tokens": prompt_tokens,
            "input_tokens_details": {"cached_tokens": 0},
            "output_tokens": 20,
            "output_tokens_details": {"reasoning_tokens": 0},
            "total_tokens": prompt_tokens + 20,
        },
    }


def events(full):
    """Yield the payloads of a streamed response. Text is cut into small pieces."""
    number = 0

    def event(kind, **fields):
        nonlocal number
        number += 1
        return {"type": kind, "sequence_number": number, **fields}

    opening = {**full, "status": "in_progress", "output": [], "usage": None}
    yield event("response.created", response=opening)
    yield event("response.in_progress", response=opening)
    for index, item in enumerate(full["output"]):
        at = {"item_id": item["id"], "output_index": index}
        if item["type"] == "message":
            text = item["content"][0]["text"]
            empty = {"type": "output_text", "text": "", "annotations": []}
            yield event("response.output_item.added", output_index=index, item={**item, "status": "in_progress", "content": []})
            yield event("response.content_part.added", **at, content_index=0, part=empty)
            for part in chunks(text):
                yield event("response.output_text.delta", **at, content_index=0, delta=part)
            yield event("response.output_text.done", **at, content_index=0, text=text)
            yield event("response.content_part.done", **at, content_index=0, part=item["content"][0])
        elif item["type"] == "reasoning":
            text = item["summary"][0]["text"]
            yield event("response.output_item.added", output_index=index, item={**item, "summary": []})
            yield event("response.reasoning_summary_part.added", **at, summary_index=0, part={"type": "summary_text", "text": ""})
            for part in chunks(text):
                yield event("response.reasoning_summary_text.delta", **at, summary_index=0, delta=part)
            yield event("response.reasoning_summary_text.done", **at, summary_index=0, text=text)
            yield event("response.reasoning_summary_part.done", **at, summary_index=0, part=item["summary"][0])
        elif item["type"] in ("tool_search_call", "compaction"):
            yield event("response.output_item.added", output_index=index, item={**item, "status": "in_progress"})
        else:
            field, kind = ("arguments", "function_call_arguments") if item["type"] == "function_call" else ("input", "custom_tool_call_input")
            yield event("response.output_item.added", output_index=index, item={**item, "status": "in_progress", field: ""})
            for part in chunks(item[field]):
                yield event(f"response.{kind}.delta", **at, delta=part)
            yield event(f"response.{kind}.done", **at, **{field: item[field]})
        yield event("response.output_item.done", output_index=index, item=item)
    yield event("response.completed", response=full)


def compacted(body, reply):
    """Reply of POST /v1/responses/compact: the new, shorter history."""
    text = "\n".join(block.text for block in reply.blocks if isinstance(block, Text))
    return {"output": [{"type": "message", "role": "user", "content": [{"type": "input_text", "text": text}]}]}


def models():
    names = ["gpt-5.5", "gpt-5.5-codex", "gpt-5.4-mini"]
    return {"object": "list", "data": [{"id": n, "object": "model", "created": 1767225600, "owned_by": "mock"} for n in names]}


def error(message):
    return {"error": {"message": message, "type": "invalid_request_error", "param": None, "code": None}}
