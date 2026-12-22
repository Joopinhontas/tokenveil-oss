"""Runs inside the container: checks the isolation, starts the fake world, drives the clients."""

import hashlib
import json
import os
import re
import socket
import ssl
import subprocess
import sys
import threading
import time
import urllib.request
from pathlib import Path

import internet
from mock_provider import serve
from plant import Project
from recorder import Recorder

CLAUDE = "/opt/clients/claude"
CODEX = "/opt/clients/codex/bin/codex"
CONNECT = "/opt/connect"
GATEWAY = "/opt/gateway"
# The program of the product: its server and its setup command replace GATEWAY and CONNECT.
TOKENVEIL = "/opt/tokenveil"
COMPANY_SERVER = "tokenveil.corp.example"

# Fictitious credentials. They share no piece, so that a leak search tells them apart.
OWN_KEY, EMPLOYEE_KEY, COMPANY_KEY = (
    hashlib.sha256(name).hexdigest()[:32] for name in (b"own", b"employee", b"company")
)


# Names the core gives to credentials, which decide where they are restored.
ENTITIES = {"SECRET": "API_SECRET", "AWS_KEY": "API_SECRET", "GITHUB_TOKEN": "API_SECRET", "JWT": "API_SECRET"}


def assert_isolated():
    """Refuse to start a real client unless there is no way out of this container."""
    interfaces = sorted(os.listdir("/sys/class/net"))
    if interfaces != ["lo"]:
        sys.exit(f"not isolated: network interfaces {interfaces}")
    for address in ("1.1.1.1", "160.79.104.10"):
        try:
            socket.create_connection((address, 443), timeout=2).close()
        except OSError:
            continue
        sys.exit(f"not isolated: {address} is reachable")
    for path in ("/home/dev/.claude", "/home/dev/.codex"):
        if os.path.exists(path):
            sys.exit(f"unexpected client configuration: {path}")


def background(target, *args):
    threading.Thread(target=target, args=args, daemon=True).start()


def wait_for_port(port, process=None, timeout=60):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if process and process.poll() is not None:
            raise RuntimeError(f"process exited with {process.returncode} before listening on {port}")
        try:
            socket.create_connection(("127.0.0.1", port), timeout=1).close()
            return
        except OSError:
            time.sleep(0.05)
    raise RuntimeError(f"nothing listens on port {port}")


class World:
    """The fake internet, shared by every lane."""

    def __init__(self, out):
        self.out = Path(out)
        self.authority = internet.Authority(self.out / "ca")
        self.ca = self.authority.ca
        self.outside = Recorder(self.out / "outside")
        self.names = self.out / "dns-names.txt"
        background(internet.serve_dns, self.names)
        self.web = serve(self.outside, ("127.0.0.1", 443), self.authority.server_context())
        for server in (self.web, serve(self.outside, ("127.0.0.1", 80))):
            background(server.serve_forever)


class Lane:
    """One set of sessions with its own home, project, mock provider and gateway."""

    def __init__(self, world, name, port, through_gateway=True, mode="local", personal_accounts=False, with_script=False):
        self.world = world
        self.name = name
        self.mode = mode
        self.dir = world.out / name
        self.home = self.dir / "home"
        self.claude_dir = self.home / ".claude"
        self.codex_dir = self.home / ".codex"
        for directory in (self.claude_dir, self.codex_dir):
            directory.mkdir(parents=True)
        self.project = Project(self.dir / "project", seed=port).build()
        self.received = Recorder(self.dir / "received")
        self.key = EMPLOYEE_KEY
        self.company_server = mode != "local" and os.path.exists(TOKENVEIL)
        self.with_script = with_script and self.company_server
        if self.company_server:
            # It only knows the official addresses, so the fake internet works for this lane.
            world.web.RequestHandlerClass.recorder = self.received
            self.base = self._start_server(port, personal_accounts)
            return
        upstream = f"http://127.0.0.1:{port}"
        background(serve(self.received, ("127.0.0.1", port)).serve_forever)
        self.base = self._start_gateway(upstream, port + 1, personal_accounts) if through_gateway else upstream

    def _start_gateway(self, upstream, port, personal_accounts):
        company = {"employee_key": EMPLOYEE_KEY, "credential": COMPANY_KEY, "personal_accounts": personal_accounts}
        settings = {
            "listen": f"127.0.0.1:{port}",
            "upstream": upstream,
            "planted": [(ENTITIES.get(planted.kind, planted.kind), planted.value) for planted in self.project.planted],
            "models": os.environ.get("TV_MODELS"),
            "company": None if self.mode == "local" else company,
        }
        log = open(self.dir / "gateway.log", "wb")
        process = subprocess.Popen([GATEWAY, json.dumps(settings)], stdout=log, stderr=log, env={"RUST_BACKTRACE": "1"})
        wait_for_port(port, process)
        return f"http://127.0.0.1:{port}"

    def _start_server(self, port, personal_accounts):
        """`tokenveil serve`, installed through its API as the wizard does."""
        certificate, key = self.world.authority.certificate(COMPANY_SERVER)
        log_path = self.dir / "server.log"
        env = {
            "TOKENVEIL_DATA_DIR": str(self.dir / "server"),
            "TOKENVEIL_LISTEN": f"127.0.0.1:{port}",
            "TOKENVEIL_MODELS_DIR": os.environ["TV_MODELS"],
            "TOKENVEIL_TLS_CERT_FILE": str(certificate),
            "TOKENVEIL_TLS_KEY_FILE": str(key),
            "SSL_CERT_FILE": str(self.world.ca),
        }
        with open(log_path, "wb") as log:
            process = subprocess.Popen([TOKENVEIL, "serve"], stdout=log, stderr=log, env=env)
        wait_for_port(port, process, timeout=180)
        address = f"https://{COMPANY_SERVER}:{port}"
        context = ssl.create_default_context(cafile=self.world.ca)
        context.verify_flags &= ~ssl.VERIFY_X509_STRICT  # The throwaway authority is minimal.
        trust = urllib.request.HTTPSHandler(context=context)
        browser = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(), trust)

        def call(path, payload):
            request = urllib.request.Request(address + path, json.dumps(payload).encode(), {"Content-Type": "application/json"})
            with browser.open(request, timeout=60) as answer:
                return json.loads(answer.read() or b"null")

        code = re.search(r"^\s+((?:[0-9A-Z]{4}-){3}[0-9A-Z]{4})\s*$", log_path.read_text(), re.MULTILINE).group(1)
        call("/api/setup/admin", {"code": code, "username": "admin", "password": "a long test password 42"})
        for provider in ("claude", "openai"):
            call("/api/admin/connections", {"provider": provider, "name": provider, "credentials": {"api_key": COMPANY_KEY}})
        rules = [{"provider": name, "enabled": personal_accounts, "groups": []} for name in ("claude", "openai")]
        call("/api/admin/connection-policy", {"personal": rules})
        call("/api/setup/complete", {})
        self.key = call("/api/keys", {"label": "e2e"})["key"]
        return f"{address}/gateway"

    def env(self, **extra):
        """A minimal environment: nothing is inherited from the caller."""
        return {
            "HOME": str(self.home),
            "PATH": "/usr/local/bin:/usr/bin:/bin",
            "LANG": "C.UTF-8",
            "TERM": "dumb",
            "NODE_EXTRA_CA_CERTS": str(self.world.ca),
            "SSL_CERT_FILE": str(self.world.ca),
            **extra,
        }

    def run(self, argv, env=None, stdin="", timeout=90):
        started = time.monotonic()
        done = subprocess.run(
            argv, cwd=self.project.root, env=env or self.env(), input=stdin, capture_output=True, text=True, timeout=timeout
        )
        with open(self.dir / "commands.log", "a", encoding="utf-8") as log:
            log.write(f"$ {argv}\nexit {done.returncode} in {time.monotonic() - started:.1f}s\n{done.stdout}\n--- stderr\n{done.stderr}\n\n")
        return done

    def connect(self, *args):
        """The command a developer runs. The key goes through standard input."""
        if self.with_script:
            return self._run_script(*args)
        command = [CONNECT, *args]
        if self.company_server:
            command = [TOKENVEIL, *args[:-1], "--account", args[-1]] if args[0] == "setup" else [TOKENVEIL, *args]
        done = self.run(command, stdin=self.key)
        if done.returncode:
            raise RuntimeError(f"connect {args}: {done.stderr}")
        return done.stdout

    def _run_script(self, action, client, _address=None, account=""):
        """The command of the page "Claude Code and Codex": nothing is installed."""
        directory = self.claude_dir if client == "claude-code" else self.codex_dir
        if action == "uninstall" and not (directory / "tokenveil-written").exists():
            return ""
        path = "disconnect" if action == "uninstall" else "connect"
        command = f"curl -fsSL {self.base.removesuffix('/gateway')}/{path}/{client}.sh | sh"
        # The clients are not in the PATH of this machine under their own name.
        env = self.env(TOKENVEIL_KEY=self.key, TOKENVEIL_ACCOUNT=account)
        done = self.run(["bash", "-o", "pipefail", "-c", command], env)
        if done.returncode:
            raise RuntimeError(f"{command}: {done.stderr}")
        return done.stdout

    def claude(self, prompt, *args, **env):
        argv = [CLAUDE, "-p", prompt, "--output-format", "stream-json", "--verbose", "--dangerously-skip-permissions"]
        argv += ["--mcp-config", str(self.project.mcp_config), *args]
        return Session(self.run(argv, self.env(**env)), "session_id")

    def codex(self, *args, **env):
        argv = [CODEX, "exec", *args, "--json", "--skip-git-repo-check", "--dangerously-bypass-approvals-and-sandbox"]
        return Session(self.run(argv, self.env(**env)), "thread_id")

    def requests(self):
        path = self.received.dir / "requests.jsonl"
        requests = [json.loads(line) for line in path.read_text().splitlines()] if path.exists() else []
        if self.company_server:
            # The clients also send usage events to the same host, without a gateway.
            requests = [r for r in requests if r["path"].split("?")[0].endswith(("/messages", "/responses"))]
        return requests


class Session:
    """What a client printed: JSON lines, the last text being the answer."""

    def __init__(self, done, identifier):
        self.exit = done.returncode
        self.output = done.stdout + done.stderr
        self.events = []
        for line in done.stdout.splitlines():
            try:
                self.events.append(json.loads(line))
            except ValueError:
                continue
        self.id = next((event[identifier] for event in self.events if event.get(identifier)), None)
        self.answer = next((text for event in reversed(self.events) if (text := _text(event))), "")


def _text(event):
    if event.get("type") == "result":
        return event.get("result") or ""
    item = event.get("item", {})
    if item.get("type") == "agent_message":
        return item["text"]
    if event.get("type") == "turn.failed":
        return event["error"]["message"]
    return ""
