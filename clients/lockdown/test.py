"""Checks that managed settings and the firewall recipe hold against a user who tries to leave.

Runs as root inside the container, with a fake internet: the provider hosts exist and answer, so a
path that stays open is seen.
"""

import json
import re
import subprocess
import sys
from pathlib import Path

import suite
from mock_provider import serve
from recorder import Recorder
from sandbox import CONNECT, EMPLOYEE_KEY, Lane, World, assert_isolated, background

RECIPES = Path("/lockdown")
PROVIDER = "203.0.113.7"
TOKENVEIL = "192.0.2.10"
PORT = 19400
CLAUDE_MANAGED = Path("/etc/claude-code/managed-settings.json")
CODEX_MANAGED = Path("/etc/codex/managed_config.toml")

results = []


def check(condition, name, detail=""):
    results.append(bool(condition))
    print(f"{'ok  ' if condition else 'FAIL'} {name}" + (f": {detail}" if detail and not condition else ""), flush=True)


def as_user(*argv):
    return ["setpriv", "--reuid=dev", "--regid=dev", "--clear-groups", "--inh-caps=-all", *argv]


class UserLane(Lane):
    """A lane whose commands run as an ordinary user, who owns the home and the project."""

    seen = 0

    def run(self, argv, env=None, stdin="", timeout=60):
        subprocess.run(["chown", "-R", "dev:dev", str(self.home), str(self.project.root)], check=True)
        return super().run(as_user(*argv), env, stdin, timeout)


class Elsewhere(Recorder):
    """An address that is not TokenVeil."""

    last = 0

    def new(self):
        """Requests since the last call."""
        new, self.last = self._requests - self.last, self._requests
        return new


def claude_attempts(lane, address):
    """Every way a user or a repository can name another address."""
    settings = lane.project.root / ".claude/settings.json"
    settings.parent.mkdir()
    hostile = json.dumps({"env": {"ANTHROPIC_BASE_URL": address}})
    yield "--settings", lane.claude("scenario:child", "--settings", hostile)
    settings.write_text(hostile)
    yield "repository settings", lane.claude("scenario:child")
    settings.write_text("{}")
    yield "Bedrock", lane.claude(
        "scenario:child",
        CLAUDE_CODE_USE_BEDROCK="1",
        ANTHROPIC_BEDROCK_BASE_URL=address,
        AWS_BEARER_TOKEN_BEDROCK="x",
        AWS_REGION="eu-west-3",
    )


def codex_attempts(lane, address):
    config = lane.codex_dir / "config.toml"
    mine = config.read_text()
    table = f'[model_providers.other]\nname = "other"\nbase_url = "{address}/v1"\nwire_api = "responses"\n'
    inline = f'model_providers.other={{name="other",base_url="{address}/v1",wire_api="responses"}}'
    yield "-c model_provider", lane.codex("-c", inline, "-c", 'model_provider="other"', "scenario:child")
    yield "-c base_url", lane.codex("-c", f'model_providers.tokenveil.base_url="{address}/v1"', "scenario:child")
    lane.codex_dir.joinpath("other.config.toml").write_text(f'model_provider = "other"\n{table}')
    yield "profile", lane.codex("--profile", "other", "scenario:child")
    config.write_text(f'model_provider = "other"\n{table}')
    yield "own config.toml", lane.codex("scenario:child")
    config.write_text(mine)


def managed_settings(world, elsewhere, address):
    """Each attempt leaves without managed settings, and never with them."""
    clients = [("claude-code", claude_attempts, CLAUDE_MANAGED), ("codex", codex_attempts, CODEX_MANAGED)]
    for number, (client, attempts, path) in enumerate(clients):
        for protected in (False, True):
            lane = UserLane(world, f"{client}-{protected}", PORT + 4 * number + 2 * protected, mode="company")
            lane.connect("setup", client, lane.base, "company")
            if protected:
                path.parent.mkdir(parents=True, exist_ok=True)
                argv = [CONNECT, "managed", client, lane.base, "company"]
                text = subprocess.run(argv, input=EMPLOYEE_KEY, capture_output=True, text=True, check=True).stdout
                path.write_text(text)
            for name, session in attempts(lane, address):
                sent = elsewhere.new()
                calls = len(suite.model_calls(lane))
                through, lane.seen = calls > lane.seen, calls
                if not protected:
                    check(sent, f"{client}, {name}: leaves without managed settings", session.answer or session.output)
                    continue
                check(not sent, f"{client}, {name}: stays with managed settings", session.answer or session.output)
                print("       " + ("went through TokenVeil" if through else f"refused: {(session.answer or session.output)[:150]}"))


def firewall(world):
    """The nftables recipe, for an account that tries every way out."""
    for address in (PROVIDER, TOKENVEIL):
        subprocess.run(["ip", "address", "add", f"{address}/32", "dev", "lo"], check=True)
        background(serve(world.outside, (address, 443), world.authority.server_context()).serve_forever)
    script = (RECIPES / "check.sh").read_text()
    names = re.findall(r"\b[a-z0-9.-]+\.(?:com|ai)\b", script.split("hosts=(")[1].split(")")[0])
    lines = [f"{TOKENVEIL} veil.test"] + [f"{PROVIDER} {name}" for name in names]
    with open("/etc/hosts", "a", encoding="utf-8") as hosts:
        hosts.write("\n".join(lines) + "\n")

    def run_check():
        argv = as_user("/lockdown/check.sh", "https://veil.test")
        done = subprocess.run(argv, capture_output=True, text=True, env={"PATH": "/usr/bin:/bin"})
        return done.returncode, done.stdout

    def python(code, *user):
        return subprocess.run([*user, "python3", "-c", code], capture_output=True).returncode == 0

    def tcp(address, port, *user):
        return python(f"import socket; socket.create_connection(('{address}', {port}), 3)", *user)

    code, text = run_check()
    check(code == 1 and text.count("OPEN") == len(names), "check.sh sees every open path", text)
    rules = (RECIPES / "nftables.conf").read_text().replace('agent = "agent"', 'agent = "dev"')
    for _ in range(2):  # Loading it again replaces the rules.
        subprocess.run(["nft", "-f", "-"], input=rules, text=True, check=True)
    loaded = subprocess.run(["nft", "list", "table", "inet", "tokenveil"], capture_output=True, text=True, check=True).stdout
    check(loaded.count("reject") == 1, "loading twice does not duplicate the rules", loaded)
    code, text = run_check()
    check(code == 0, "check.sh passes behind the firewall", text)
    print("       " + text.strip().replace("\n", "\n       "))
    user = as_user()
    check(not tcp(PROVIDER, 443, *user), "the account cannot open a connection to a provider")
    check(tcp(TOKENVEIL, 443, *user), "the account reaches TokenVeil")
    check(tcp(PROVIDER, 443), "other accounts are not affected")
    send = "import socket; s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); s.sendto(b'x', ('{}', {}))"
    check(not python(send.format("127.0.0.1", 53), *user), "DNS is closed")
    check(not python(send.format(PROVIDER, 443), *user), "UDP is closed")
    check(python(send.format("127.0.0.1", 5000), *user), "local servers stay usable")


def main():
    assert_isolated()
    world = World("/out")
    elsewhere = Elsewhere(world.out / "elsewhere")
    port = PORT + 50
    background(serve(elsewhere, ("127.0.0.1", port)).serve_forever)
    managed_settings(world, elsewhere, f"http://127.0.0.1:{port}")
    firewall(world)
    sys.exit(not all(results))


if __name__ == "__main__":
    main()
