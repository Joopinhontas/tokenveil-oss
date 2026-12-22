"""Drives the real clients through a gateway and checks what left, what came back, what is on disk.

Runs inside the container, see run.sh. Each lane is independent and runs in its own thread.
"""

import argparse
import base64
import json
import os
import sys
import threading
import time
import traceback

import leaks
import scripts
from plant import Planted
from sandbox import CLAUDE, COMPANY_KEY, OWN_KEY, TOKENVEIL, Lane, World, assert_isolated

FIRST_PORT = 18640


class Checks:
    """Results of one lane."""

    def __init__(self, lane):
        self.lane = lane
        self.failures = []
        self.passed = 0

    def that(self, condition, name, detail=""):
        if condition:
            self.passed += 1
        else:
            self.failures.append(f"{name}: {detail}" if detail else name)

    def session(self, session, expected):
        """The client finished and shows the developer real values, not tokens."""
        self.that(session.exit == 0, "client exit code", f"{session.exit} {session.answer[:300]}")
        self.that(expected in session.answer, f"answer contains {expected}", session.answer[:300])


# What the clients must achieve. Each lane starts with a project full of planted values.


def claude_tour(lane, checks):
    project = lane.project
    lane.connect("setup", "claude-code", lane.base, lane.mode)
    first = lane.claude("scenario:tour", ANTHROPIC_API_KEY=OWN_KEY)
    checks.session(first, f"Contact {project.smtp}, customer {project.customer}, account {project.iban}.")
    tour_results(lane, checks)
    resumed = lane.claude("scenario:recall", "--resume", first.id, ANTHROPIC_API_KEY=OWN_KEY)
    checks.session(resumed, f"Still working with {project.customer}.")
    compacted = lane.claude("/compact", "--resume", first.id, ANTHROPIC_API_KEY=OWN_KEY)
    checks.that(compacted.exit == 0, "compaction", compacted.output[-300:])
    after = lane.claude("scenario:recall", "--resume", first.id, ANTHROPIC_API_KEY=OWN_KEY)
    checks.session(after, f"Still working with {project.customer}.")


def codex_tour(lane, checks):
    project = lane.project
    lane.codex_dir.joinpath("config.toml").write_text(codex_mcp(project))
    codex_login(lane)
    lane.connect("setup", "codex", lane.base, lane.mode)
    first = lane.codex("scenario:tour")
    checks.session(first, f"Contact {project.smtp}, customer {project.customer}, account {project.iban}.")
    tour_results(lane, checks)
    checks.session(lane.codex("resume", first.id, "scenario:recall"), f"Still working with {project.customer}.")


def tour_results(lane, checks):
    """The edits are on disk with the real values, and tools received the real values."""
    project = lane.project
    edited = (project.root / ".env").read_text()
    checks.that(f"SMTP_USER={project.smtp}\nSMTP_REPLY_TO={project.customer}\n" in edited, "edited file")
    notes = project.root / "notes.txt"
    expected = scripts.NOTES.format(smtp=project.smtp, customer=project.customer, iban=project.iban, database=project.database)
    checks.that(notes.exists() and notes.read_text() == expected, "new file")
    calls = project.mcp_log.read_text() if project.mcp_log.exists() else "not called"
    checks.that(json.dumps({"email": project.customer}) in calls, "MCP tool arguments", calls)


def claude_agents(lane, checks):
    lane.connect("setup", "claude-code", lane.base, lane.mode)
    session = lane.claude("scenario:agents", ANTHROPIC_API_KEY=OWN_KEY)
    checks.session(session, f"Contact {lane.project.smtp}")
    agents = {thread(lane, request)[1] for request in model_calls(lane)}
    checks.that(len(agents) == 3, "two subagents", agents)


def codex_agents(lane, checks):
    codex_login(lane)
    lane.connect("setup", "codex", lane.base, lane.mode)
    session = lane.codex("scenario:agents")
    checks.session(session, f"Contact {lane.project.smtp}")
    threads = {dict(request["headers"]).get("thread-id") for request in lane.requests()} - {None}
    checks.that(len(threads) == 3, "two subagents", threads)


def codex_compaction(lane, checks):
    codex_login(lane)
    lane.connect("setup", "codex", lane.base, lane.mode)
    first = lane.codex("scenario:full")
    checks.session(first, f"customer {lane.project.customer}")
    checks.session(lane.codex("resume", first.id, "scenario:recall"), f"Still working with {lane.project.customer}.")


def together(lane, checks):
    """Both clients at the same time through one gateway."""
    codex_login(lane)
    lane.connect("setup", "claude-code", lane.base, lane.mode)
    lane.connect("setup", "codex", lane.base, lane.mode)
    sessions = []
    runs = [
        lambda: sessions.append(lane.claude("scenario:child", ANTHROPIC_API_KEY=OWN_KEY)),
        lambda: sessions.append(lane.claude("scenario:child", ANTHROPIC_API_KEY=OWN_KEY)),
        lambda: sessions.append(lane.codex("scenario:child")),
    ]
    threads = [threading.Thread(target=run) for run in runs]
    for thread in threads:
        thread.start()
    for thread in threads:
        thread.join()
    for session in sessions:
        checks.session(session, f"customer {lane.project.customer}")
    checks.that(len(sessions) == 3, "three sessions")


# Where a credential is put back, and where it is not.


def claude_credentials(lane, checks):
    lane.connect("setup", "claude-code", lane.base, lane.mode)
    session = lane.claude("scenario:credentials", ANTHROPIC_API_KEY=OWN_KEY)
    credentials_stay_home(lane, checks, session)


def codex_credentials(lane, checks):
    lane.codex_dir.joinpath("config.toml").write_text(codex_mcp(lane.project))
    codex_login(lane)
    lane.connect("setup", "codex", lane.base, lane.mode)
    credentials_stay_home(lane, checks, lane.codex("scenario:credentials"))


def codex_program(lane, checks):
    codex_login(lane)
    lane.connect("setup", "codex", lane.base, lane.mode)
    session = lane.codex("scenario:program")
    checks.session(session, "Finished.")
    project = lane.project
    environment = (project.root / ".env").read_text()
    checks.that(f"\nGITHUB_TOKEN={project.github}\n" in environment, "credential not damaged")
    checks.that(not scripts.TOKEN.search(environment), "no token written in the file")
    checks.that("PLACE=" not in environment and "SECOND=" not in environment, "the refused patches changed nothing")
    checks.that(f"\nCOPY={project.github}\n" in environment, "the advice of the refusal works")
    checks.that(f"\nSMTP_REPLY_TO={project.customer}\n" in environment, "a patch without a credential is applied")
    # The person sees the reason in the terminal, and the model in its next request.
    checks.that(session.output.count("TokenVeil blocked this command") >= 3, "each refusal is shown")
    told = [text for text in outputs(lane) if "TokenVeil blocked this command" in text]
    checks.that(len(told) >= 3, "the model is told why", outputs(lane)[-4:])


def outputs(lane):
    """What the tools of Codex answered, in the last request."""
    body = json.loads((lane.received.dir / model_calls(lane)[-1]["body"]).read_text())
    return [json.dumps(item["output"]) for item in body["input"] if item.get("type") == "custom_tool_call_output"]


def credentials_stay_home(lane, checks, session):
    """Restored in edited files, withheld from everything that runs or sends."""
    project = lane.project
    checks.session(session, "Finished.")
    checks.that("TokenVeil blocked this command" in session.output, "the refused command explains why")
    environment = (project.root / ".env").read_text()
    checks.that(f"\nBACKUP_TOKEN={project.github}\n" in environment, "edited file holds the real credential", environment)
    checks.that(f"\nGITHUB_TOKEN={project.github}\n" in environment, "credential not damaged by a command", environment)
    for path in files(project.root):
        if ".git" not in path.relative_to(project.root).parts:
            checks.that(not scripts.TOKEN.search(path.read_text()), "token written in a file", path.name)
    customers = (project.root / "data/customers.csv").read_text()
    checks.that(project.customer in customers, "file not truncated by a redirection", customers)
    calls = project.mcp_log.read_text() if project.mcp_log.exists() else ""
    checks.that(calls, "MCP tool called")
    checks.that(project.github not in calls, "credential withheld from an MCP tool", calls)


# Company and personal accounts.


def claude_company(lane, checks):
    """A leftover personal login and leftover shell variables must not be used."""
    claude_login(lane)
    lane.connect("setup", "claude-code", lane.base, lane.mode)
    session = lane.claude("scenario:child", ANTHROPIC_API_KEY=OWN_KEY, ANTHROPIC_AUTH_TOKEN=OWN_KEY)
    checks.session(session, f"customer {lane.project.customer}")
    company_credentials(lane, checks)


def claude_company_fresh(lane, checks):
    """No other credential: the TokenVeil key is the only one Claude Code can send to its vendor."""
    lane.connect("setup", "claude-code", lane.base, lane.mode)
    first = lane.claude("scenario:child")
    checks.session(first, f"customer {lane.project.customer}")
    # Some versions only send the key to their vendor in a resumed conversation.
    resumed = lane.claude("scenario:recall", "--resume", first.id)
    checks.session(resumed, f"Still working with {lane.project.customer}.")
    company_credentials(lane, checks)


def codex_company(lane, checks):
    codex_login(lane)
    lane.connect("setup", "codex", lane.base, lane.mode)
    session = lane.codex("scenario:child", OPENAI_API_KEY=OWN_KEY)
    checks.session(session, f"customer {lane.project.customer}")
    company_credentials(lane, checks)


def company_credentials(lane, checks):
    for request in model_calls(lane):
        sent = {value.removeprefix("Bearer ") for value in credentials(request)}
        checks.that(sent == {COMPANY_KEY}, "credential received by the provider", sent)
    workstation = [(str(path), path.read_bytes()) for path in files(lane.home, lane.project.root)]
    found = leaks.search([Planted("server", "SECRET", COMPANY_KEY)], workstation)
    checks.that(not found, "company credential on the workstation", found)


def too_old(lane, checks, session):
    """Before 2.1.341, Claude Code cannot send the TokenVeil key next to a personal login."""
    version = lane.run([CLAUDE, "--version"]).stdout.split()[0]
    if tuple(map(int, version.split("."))) >= (2, 1, 341):
        return False
    checks.that("2.1.341 or later" in session.answer, "the refusal names the version", session.answer[:400])
    checks.that(not lane.requests(), "nothing was sent", len(lane.requests()))
    return True


def claude_personal(lane, checks):
    claude_login(lane)
    lane.connect("setup", "claude-code", lane.base, lane.mode)
    session = lane.claude("scenario:child")
    if too_old(lane, checks, session):
        return
    checks.session(session, f"customer {lane.project.customer}")
    personal_credentials(lane, checks)


def codex_personal(lane, checks):
    codex_login(lane, chatgpt=True)
    lane.connect("setup", "codex", lane.base, lane.mode)
    session = lane.codex("scenario:child")
    checks.session(session, f"customer {lane.project.customer}")
    personal_credentials(lane, checks)


def personal_credentials(lane, checks):
    for request in model_calls(lane):
        sent = credentials(request)
        checks.that(sent and all(OWN_KEY in value for value in sent), "own credential forwarded", sent)
        checks.that("x-tokenveil-key" not in headers(request), "TokenVeil key removed")


def claude_refused(lane, checks):
    claude_login(lane)
    lane.connect("setup", "claude-code", lane.base, lane.mode)
    session = lane.claude("scenario:child")
    if not too_old(lane, checks, session):
        refused(lane, checks, session)


def codex_refused(lane, checks):
    codex_login(lane, chatgpt=True)
    lane.connect("setup", "codex", lane.base, lane.mode)
    refused(lane, checks, lane.codex("scenario:child"))


def refused(lane, checks, session):
    checks.that("personal accounts are turned off" in session.answer, "readable refusal", session.answer[:400])
    checks.that(not lane.requests(), "nothing was sent", len(lane.requests()))


# Fixtures.


def codex_mcp(project):
    command, args = json.dumps(project.mcp["command"]), json.dumps(project.mcp["args"])
    return f"# mine\n[mcp_servers.crm]\ncommand = {command}\nargs = {args}\n"


def codex_login(lane, chatgpt=False):
    """The file Codex writes after a login, with fictitious credentials."""
    login = {"auth_mode": "apikey", "OPENAI_API_KEY": OWN_KEY}
    if chatgpt:

        def part(value):
            return base64.urlsafe_b64encode(json.dumps(value).encode()).decode().rstrip("=")

        account = {"chatgpt_plan_type": "pro", "chatgpt_account_id": "account", "chatgpt_user_id": "user"}
        claims = {"email": "own@perso.example", "exp": int(time.time()) + 86400, "https://api.openai.com/auth": account}
        token = f"{part({'alg': 'none'})}.{part(claims)}.{OWN_KEY}"
        tokens = {"id_token": token, "access_token": token, "refresh_token": OWN_KEY, "account_id": "account"}
        now = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
        login = {"auth_mode": "chatgpt", "OPENAI_API_KEY": None, "tokens": tokens, "last_refresh": now}
    lane.codex_dir.joinpath("auth.json").write_text(json.dumps(login))


def claude_login(lane):
    """The file Claude Code writes on Linux after a claude.ai login, with fictitious credentials."""
    login = {
        "accessToken": OWN_KEY,
        "refreshToken": OWN_KEY,
        "expiresAt": int(time.time() * 1000) + 86_400_000,
        "scopes": ["user:inference", "user:profile"],
        "subscriptionType": "pro",
    }
    lane.claude_dir.joinpath(".credentials.json").write_text(json.dumps({"claudeAiOauth": login}))


def headers(request):
    return {name.lower(): value for name, value in request["headers"]}


def credentials(request):
    return [value for name, value in headers(request).items() if name in ("authorization", "x-api-key")]


def model_calls(lane):
    return [request for request in lane.requests() if request["path"].split("?")[0].endswith(("/messages", "/responses"))]


def files(*roots):
    return [path for root in roots for path in root.rglob("*") if path.is_file()]


# Checks common to every lane.


def thread(lane, request):
    """What tells one conversation of a lane from another."""
    sent = headers(request)
    if "thread-id" in sent:
        return sent["thread-id"]
    agent = sent.get("x-claude-code-agent-id")
    if lane.name == "claude_agents" and not any("x-claude-code-agent-id" in headers(r) for r in lane.requests()):
        # Old versions do not name their subagents, but each has its own first message.
        body = json.loads((lane.received.dir / request["body"]).read_bytes())
        agent = canonical(body["messages"][0])["content"][-1]["text"][:80]
    return sent.get("x-claude-code-session-id"), agent


def history_is_stable(lane, checks):
    """A conversation already sent goes back byte for byte: signatures and prompt caches need it."""
    previous = {}
    for request in model_calls(lane):
        body = json.loads((lane.received.dir / request["body"]).read_bytes())
        if "max_tokens" in body and not body.get("tools"):
            continue  # Side question with its own short history.
        items = body.get("messages") or body.get("input")
        # Codex leaves its list of tools out of the request that compacts the conversation.
        messages = [json.dumps(canonical(item)) for item in items if item.get("type") != "additional_tools"]
        key = thread(lane, request)
        before = previous.get(key)
        previous[key] = messages
        if before and len(messages) > len(before):
            changed = next((i for i, (old, new) in enumerate(zip(before, messages)) if old != new), None)
            detail = changed is not None and f"request {request['n']}, item {changed}"
            checks.that(changed is None, "history changed", detail)


def canonical(item):
    """Claude Code moves its cache marks, and writes a marked text as a list of one block."""
    if isinstance(item, list):
        return [canonical(value) for value in item]
    if not isinstance(item, dict):
        return item
    item = {name: canonical(value) for name, value in item.items() if name != "cache_control"}
    if isinstance(item.get("content"), str):
        item["content"] = [{"type": "text", "text": item["content"]}]
    return item


def nothing_leaked(lane, checks):
    keys = [Planted("employee key", "SECRET", lane.key)]
    found = leaks.search(lane.project.planted + keys, leaks.captured(lane.received.dir))
    for planted, sources in found.items():
        checks.that(False, "LEAK", f"{planted.kind} from {planted.place} in {sources[:4]}")
    checks.that(not found, "nothing leaked")


def everything_arrives(lane, checks):
    """Without a gateway every value must be found: this proves that the search works."""
    found = leaks.search(lane.project.planted, leaks.captured(lane.received.dir))
    missing = [planted for planted in lane.project.planted if planted not in found]
    checks.that(not missing, "values not detected", missing)


def setup_is_reversible(lane, checks):
    for client in ("claude-code", "codex"):
        lane.connect("uninstall", client)
    checks.that(not (lane.claude_dir / "settings.json").exists(), "Claude Code settings removed")
    left = [path.name for path in files(lane.claude_dir, lane.codex_dir) if "tokenveil" in path.name]
    checks.that(not left, "TokenVeil files removed", left)
    config = lane.codex_dir / "config.toml"
    # Codex itself records here that the project is trusted: this must survive.
    text = config.read_text() if config.exists() else ""
    checks.that("tokenveil" not in text.replace(str(lane.dir), ""), "Codex settings removed", text)


CREDENTIALS = [claude_credentials, codex_credentials, codex_program]
LOCAL = [claude_tour, codex_tour, claude_agents, codex_agents, codex_compaction, together]
MODES = [
    (claude_company, "company", False),
    (claude_company_fresh, "company", False),
    (codex_company, "company", False),
    (claude_personal, "personal", True),
    (codex_personal, "personal", True),
    (claude_refused, "personal", False),
    (codex_refused, "personal", False),
]


def run(world, scenario, number, through_gateway, results, mode, personal_accounts):
    started = time.monotonic()
    # Both ways to connect are used: the program in the long sessions, the script of the server elsewhere.
    with_script = any(scenario is lane[0] for lane in MODES)
    lane = Lane(world, scenario.__name__, FIRST_PORT + 2 * number, through_gateway, mode, personal_accounts, with_script)
    checks = Checks(lane)
    try:
        scenario(lane, checks)
        if scenario not in (claude_personal, claude_refused, codex_refused):
            checks.that(model_calls(lane), "the provider was called")
        history_is_stable(lane, checks)
        if through_gateway:
            nothing_leaked(lane, checks)
        elif scenario in (claude_tour, codex_tour):
            everything_arrives(lane, checks)
        setup_is_reversible(lane, checks)
    except Exception:
        checks.that(False, "scenario crashed", traceback.format_exc())
    results[scenario.__name__] = (checks, time.monotonic() - started)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", default="/out")
    parser.add_argument("--direct", action="store_true", help="without a gateway: every value must be found")
    parser.add_argument("--only", help="name of one lane")
    args = parser.parse_args()
    assert_isolated()
    world = World(args.out)
    lanes = [(scenario, "local", False) for scenario in LOCAL]
    if os.path.exists(TOKENVEIL):
        # `tokenveil setup` already refuses a personal account that is not allowed.
        allowed = [lane for lane in MODES if lane[0] not in (claude_refused, codex_refused)]
        lanes = [(claude_tour, "company", False), (codex_tour, "company", False), *allowed]
    elif not args.direct:
        lanes += [(scenario, "local", False) for scenario in CREDENTIALS] + MODES
    results = {}
    threads = [
        threading.Thread(target=run, args=(world, scenario, number, not args.direct, results, mode, personal))
        for number, (scenario, mode, personal) in enumerate(lanes)
        if args.only in (None, scenario.__name__)
    ]
    # The real engine needs the processor for itself.
    together = 1 if os.environ.get("TV_MODELS") else len(threads)
    for first in range(0, len(threads), together or 1):
        batch = threads[first : first + together]
        for thread in batch:
            thread.start()
        for thread in batch:
            thread.join()

    lanes_run = [checks.lane for checks, _ in results.values()]
    planted = [value for lane in lanes_run for value in lane.project.planted]
    # A client may also call its vendor directly, with the credential meant for the gateway.
    planted += [Planted(f"employee key, {lane.name}", "SECRET", lane.key) for lane in lanes_run]
    outside = leaks.search(planted, leaks.captured(world.outside.dir))
    for name, (checks, seconds) in sorted(results.items()):
        calls = len(checks.lane.requests())
        print(f"{'FAIL' if checks.failures else 'ok  '} {name:17} {checks.passed:3} checks, {calls:3} requests, {seconds:5.1f} s")
        for failure in checks.failures:
            print(f"       {failure}")
    for value, sources in outside.items():
        print(f"FAIL  {value.kind} from {value.place} was sent to another host: {sources}")
    if world.names.exists():
        print("hosts contacted outside the gateway:", ", ".join(sorted(set(world.names.read_text().split()))))
    sys.exit(bool(outside or not results or any(checks.failures for checks, _ in results.values())))


if __name__ == "__main__":
    main()
