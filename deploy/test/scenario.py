"""Parts of the acceptance test that talk HTTP. Started by acceptance.py in a
container that shares the network namespace of the server: 127.0.0.1 is the
server on port 8500, and the mock AI provider is api.openai.com on port 443, with
a certificate made for the test.

Reads a state on standard input, and writes the completed one on standard output.
"""

import http.cookiejar
import json
import ssl
import sys
import threading
import time
import urllib.error
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

SERVER = "http://127.0.0.1:8500"
PASSWORD = "fictitious pass phrase 42"
COMPANY_KEY = "company-" + "k" * 24
PERSONAL_KEY = "personal-" + "p" * 24


class Provider(BaseHTTPRequestHandler):
    """Mock of OpenAI. Repeats the last message, so that the reply holds
    every token it was sent, and records every request."""

    received = []

    def log_message(self, *_):
        pass

    def do_GET(self):
        self.record(b"")
        self.answer("application/json", json.dumps({"object": "list", "data": [
            {"id": "gpt-mock", "object": "model", "created": 0, "owned_by": "mock"},
        ]}).encode())

    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("Content-Length", 0)))
        self.record(body)
        request = json.loads(body)
        content = request["messages"][-1]["content"]
        if isinstance(content, list):
            content = "".join(part.get("text", "") for part in content)
        usage = {"prompt_tokens": 11, "completion_tokens": 7, "total_tokens": 18}
        common = {"id": "mock", "created": 0, "model": request["model"]}
        if not request.get("stream"):
            message = {"role": "assistant", "content": content}
            choice = {"index": 0, "message": message, "finish_reason": "stop"}
            reply = {**common, "object": "chat.completion", "choices": [choice], "usage": usage}
            return self.answer("application/json", json.dumps(reply).encode())
        # Small pieces, so that tokens are cut between two events.
        pieces = [{"delta": {"content": content[i:i + 5]}} for i in range(0, len(content), 5)]
        pieces.append({"delta": {}, "finish_reason": "stop"})
        events = [{"choices": [{"index": 0, "finish_reason": None, **piece}]} for piece in pieces]
        events.append({"choices": [], "usage": usage})
        lines = [json.dumps({**common, "object": "chat.completion.chunk", **e}) for e in events]
        stream = "".join(f"data: {line}\n\n" for line in [*lines, "[DONE]"])
        return self.answer("text/event-stream", stream.encode())

    def record(self, body):
        self.received.append(f"{self.path}\n{self.headers}\n".encode() + body)

    def answer(self, kind, body):
        self.send_response(200)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


class Browser:
    """One signed-in person."""

    def __init__(self):
        jar = urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar())
        self.opener = urllib.request.build_opener(jar, urllib.request.ProxyHandler({}))
        self.submissions = 0

    def send(self, method, path, payload=None, headers=None):
        body = None if payload is None else json.dumps(payload).encode()
        headers = {"Content-Type": "application/json", **(headers or {})}
        request = urllib.request.Request(SERVER + path, body, headers, method=method)
        self.submissions += method != "GET"
        try:
            with self.opener.open(request, timeout=60) as answer:
                return answer.status, answer.read().decode()
        except urllib.error.HTTPError as error:
            return error.code, error.read().decode()

    def call(self, method, path, payload=None, headers=None):
        status, body = self.send(method, path, payload, headers)
        expect(status < 300, f"{method} {path} answered {status}: {body}")
        return json.loads(body) if body else None

    def sign_in(self, username):
        self.call("POST", "/api/login", {"username": username, "password": PASSWORD})
        return self

    def chat(self, message, source="company"):
        """Sends a message in a new conversation. Returns its id and the reply shown."""
        conversation = self.call("POST", "/api/conversations", {})["id"]
        status, body = self.send(
            "POST", f"/api/conversations/{conversation}/messages/stream",
            {"content": message, "anonymize": True, "provider": "openai", "model": "gpt-mock",
             "source": source},
        )
        events = [json.loads(line[6:]) for line in body.splitlines() if line.startswith("data: ")]
        final = next((event for event in events if event.get("done")), None)
        return conversation, (final or {}).get("text"), (status, body)


def expect(condition, message):
    if not condition:
        raise SystemExit(f"UNEXPECTED: {message}")


def message_with(planted):
    return (
        f"Bonjour, je suis {planted['person']}, joignable au {planted['phone']} ou "
        f"{planted['email']}. Mon IBAN : {planted['iban']}. Le serveur est {planted['address']} "
        f"et la configuration contient ANTHROPIC_API_KEY={planted['key']}"
    )


def check_received(planted, credential):
    """Nothing real, and only the expected credential, ever reached the provider."""
    everything = b"\n".join(Provider.received)
    for name, value in planted.items():
        for form in (value, value.replace(" ", ""), json.dumps(value)[1:-1]):
            expect(form.encode() not in everything, f"the provider received the {name}")
    posts = [request for request in Provider.received if b'"messages"' in request]
    expect(posts, "the provider received no message")
    for request in posts:
        expect(credential.encode() in request, "a message came without the expected credential")
        expect(b"_1>" in request, "a message came without any token")
    for other in {COMPANY_KEY, PERSONAL_KEY} - {credential}:
        expect(other.encode() not in everything, "the provider received another credential")
    Provider.received.clear()
    return len(posts)


def first_chat(state):
    admin = Browser()
    status = admin.call("GET", "/api/setup/status")
    expect(status == {"needed": True, "step": "admin"}, status)
    account = {"username": "admin", "password": PASSWORD}
    refused, _ = Browser().send("POST", "/api/setup/admin", {**account, "code": "AAAA-AAAA-AAAA-AAAA"})
    expect(refused == 403, f"a wrong setup code gave {refused}")

    admin.call("POST", "/api/setup/admin", {**account, "code": state["code"]})
    connection = admin.call("POST", "/api/admin/connections", {
        "provider": "openai", "name": "Company contract",
        "credentials": {"api_key": COMPANY_KEY},
    })
    tested = admin.call("POST", f"/api/admin/connections/{connection['id']}/test")
    expect(tested["ok"], tested)
    admin.call("POST", "/api/setup/complete")
    expect(not admin.call("GET", "/api/setup/status")["needed"], "the wizard is not finished")
    errors = [c for c in admin.call("GET", "/api/admin/health") if c["state"] == "error"]
    expect(not errors, errors)

    message = message_with(state["planted"])
    conversation, reply, raw = admin.chat(message)
    expect(reply == message, f"the reply shown is not the original: {raw}")
    check_received(state["planted"], COMPANY_KEY)
    return {
        "planted": state["planted"], "conversation": conversation, "requests": admin.submissions,
        "secrets": [COMPANY_KEY, PERSONAL_KEY, PASSWORD],
    }


def through_gateway(key, message, headers=None):
    payload = {"model": "gpt-mock", "messages": [{"role": "user", "content": message}]}
    return Browser().send(
        "POST", "/gateway/openai/v1/chat/completions", payload,
        {"Authorization": f"Bearer {key}", **(headers or {})},
    )


def usage_of(admin, name):
    """Tokens of one person. The count is written just after the end of a reply."""
    time.sleep(0.5)
    rows = admin.call("GET", "/api/admin/usage?group_by=user")
    return next((row for row in rows if row["label"] == name), None)


def employees(state):
    admin = Browser().sign_in("admin")
    message = message_with(state["planted"])
    keys = {}
    for name in ("alice", "bruno"):
        admin.call("POST", "/api/admin/users", {"username": name, "password": PASSWORD, "role": "user"})
        employee = Browser().sign_in(name)
        _, reply, raw = employee.chat(message)
        expect(reply == message, f"{name} did not get the original back: {raw}")
        keys[name] = employee.call("POST", "/api/keys", {"label": "agent"})["key"]
        status, body = through_gateway(keys[name], message)
        expect(status == 200, f"the gateway answered {status} to {name}: {body}")
        reply = json.loads(body)["choices"][0]["message"]["content"]
        expect(reply == message, f"the gateway did not restore the reply: {reply}")
    everything = b"\n".join(Provider.received)
    for key in keys.values():
        expect(key.encode() not in everything, "the provider received a TokenVeil key")
    expect(check_received(state["planted"], COMPANY_KEY) == 4, "four messages were expected")

    for name in keys:
        row = usage_of(admin, name)
        expect(row and row["input_tokens"] == 22 and row["output_tokens"] == 14, f"{name}: {row}")
    return {**state, "keys": keys, "secrets": [*state["secrets"], *keys.values()]}


def personal_accounts(state):
    admin, alice = Browser().sign_in("admin"), Browser().sign_in("alice")
    message = message_with(state["planted"])
    own = {"X-TokenVeil-Key": state["keys"]["alice"]}

    def policy(enabled):
        rule = {"provider": "openai", "enabled": enabled, "groups": []}
        admin.call("POST", "/api/admin/connection-policy", {"personal": [rule]})

    def attempts():
        """The employee's own credential: stored, used in the chat, sent to the gateway."""
        link, _ = alice.send("POST", "/api/account/openai/link", {"api_key": PERSONAL_KEY})
        _, reply, _ = alice.chat(message, source="personal")
        gateway, _ = through_gateway(PERSONAL_KEY, message, own)
        return link < 300, reply == message, gateway == 200

    def refused(moment):
        expect(attempts() == (False, False, False), f"personal accounts are not refused {moment}")
        expect(not Provider.received, f"a refused request reached the provider {moment}")

    refused("by default")
    policy(True)
    expect(attempts() == (True, True, True), "personal accounts are allowed, but do not work")
    expect(check_received(state["planted"], PERSONAL_KEY) == 2, "two messages were expected")
    policy(False)
    refused("once switched off")
    return state


def unattended(state):
    """Everything came from the configuration: no wizard, and an imposed policy."""
    admin = Browser()
    expect(not admin.call("GET", "/api/setup/status")["needed"], "the wizard is not finished")
    admin.sign_in("admin")
    message = message_with(state["planted"])
    _, reply, raw = admin.chat(message)
    expect(reply == message, f"the reply shown is not the original: {raw}")
    check_received(state["planted"], COMPANY_KEY)
    rule = {"provider": "openai", "enabled": True, "groups": []}
    status, _ = admin.send("POST", "/api/admin/connection-policy", {"personal": [rule]})
    expect(status >= 400, "an imposed setting was changed")
    return state


def old_conversation(state):
    admin = Browser().sign_in("admin")
    messages = admin.call("GET", f"/api/conversations/{state['conversation']}/messages")
    expect(message_with(state["planted"]) in json.dumps(messages, ensure_ascii=False), messages)
    return state


def main():
    scenarios = (first_chat, employees, personal_accounts, old_conversation, unattended)
    scenario = next(s for s in scenarios if s.__name__ == sys.argv[1])
    provider = ThreadingHTTPServer(("127.0.0.1", 443), Provider)
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain("/provider/provider.pem", "/provider/provider.key")
    provider.socket = context.wrap_socket(provider.socket, server_side=True)
    threading.Thread(target=provider.serve_forever, daemon=True).start()
    print(json.dumps(scenario(json.load(sys.stdin))))


if __name__ == "__main__":
    main()
