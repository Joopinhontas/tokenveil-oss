#!/usr/bin/env python3
"""Installs TokenVeil as a company would, without any network, and uses it.

    python3 deploy/test/acceptance.py --image tokenveil:latest

From an empty directory holding only the published compose file: start, read the
setup code, go through the wizard, chat, add employees, use the gateway, back
up, restore in a second empty instance, and install a third one from its
configuration alone. The containers have no network at all: a mock of OpenAI
runs inside their network namespace, and everything it receives is searched for
the planted values.

Standard library only. Needs Docker, Compose, openssl, and the image of PYTHON.
"""

import argparse
import json
import re
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from scenario import COMPANY_KEY, PASSWORD

HERE = Path(__file__).resolve().parent
PUBLISHED = HERE.parent.parent / "docker-compose.yml"
PYTHON = "python:3.12-alpine"
CODE = re.compile(r"^\s+((?:[0-9A-Z]{4}-){3}[0-9A-Z]{4})\s*$", re.MULTILINE)

# The only differences with what a company runs: the image under test, no network
# instead of a published port, and a mock in the place of OpenAI.
OVERRIDE = """\
services:
  tokenveil:
    image: {image}
    network_mode: none
    ports: !reset []
    cpus: 3
    extra_hosts: ["api.openai.com:127.0.0.1"]
    volumes: ["{provider}/authority.pem:/run/authority.pem:ro"]
    environment:
      SSL_CERT_FILE: /run/authority.pem
"""

# What docs/install/company-contract.md tells to add for an automated deployment.
UNATTENDED = """\
      TOKENVEIL_ADMIN_USERNAME: admin
      TOKENVEIL_ADMIN_PASSWORD_FILE: /run/secrets/admin_password
      TOKENVEIL_COMPANY_CONNECTION_FILE: /run/secrets/company_connection
      TOKENVEIL_PERSONAL_ACCOUNTS: none
    secrets: [admin_password, company_connection]
secrets:
  admin_password: { file: ./password }
  company_connection: { file: ./connection.json }
"""


def run(*command, stdin=None, check=True, **options):
    result = subprocess.run(command, input=stdin, capture_output=True, **options)
    if check and result.returncode:
        output = (result.stdout + result.stderr).decode(errors="replace")
        raise SystemExit(f"failed: {' '.join(map(str, command))}\n{output}")
    return result


class Installation:
    """One company directory."""

    def __init__(self, parent, name, image, extra=""):
        self.directory = Path(parent) / name
        self.directory.mkdir()
        self.project = f"tv-acceptance-{Path(parent).name.lower()}-{name}"
        shutil.copy(PUBLISHED, self.directory / "docker-compose.yml")
        self.provider = Path(parent) / "provider"
        override = OVERRIDE.format(image=image, provider=self.provider) + extra
        (self.directory / "docker-compose.override.yml").write_text(override)

    def compose(self, *arguments, **options):
        return run("docker", "compose", "-p", self.project, *arguments, cwd=self.directory, **options)

    def tokenveil(self, *arguments, **options):
        return self.compose("exec", "-T", "tokenveil", "tokenveil", *arguments, **options)

    def logs(self):
        result = self.compose("logs", "--no-log-prefix", "tokenveil")
        return (result.stdout + result.stderr).decode()

    def setup_code(self):
        deadline = time.monotonic() + 60
        while time.monotonic() < deadline:
            if found := CODE.search(self.logs()):
                return found.group(1)
            time.sleep(0.2)
        raise SystemExit(f"no setup code after 60 s\n{self.logs()}")

    def scenario(self, name, state):
        """Runs a part of scenario.py inside the network namespace of the server."""
        container = self.compose("ps", "-q", "tokenveil").stdout.decode().strip()
        result = run(
            "docker", "run", "--rm", "-i", "--network", f"container:{container}",
            "-v", f"{HERE}:/test:ro", "-v", f"{self.provider}:/provider:ro", PYTHON, "python", "-B", "/test/scenario.py", name,
            stdin=json.dumps(state).encode(), check=False,
        )
        sys.stderr.write(result.stderr.decode())
        if result.returncode:
            raise SystemExit(f"scenario {name} failed\n--- server log\n{self.logs()}")
        return json.loads(result.stdout)

    def remove(self):
        self.compose("down", "--volumes", "--timeout", "1", check=False)


def step(title):
    print(f"[{time.monotonic() - START:6.1f} s] {title}", flush=True)


def install_and_use(company, planted):
    step("docker compose up -d")
    company.compose("up", "-d")
    code = company.setup_code()
    step("setup code read in the logs")
    state = company.scenario("first_chat", {"code": code, "planted": planted})
    step(f"first protected chat done ({state['requests']} form submissions)")
    state = company.scenario("employees", state)
    step("two employees used the company contract, in the chat and through the gateway")
    state = company.scenario("personal_accounts", state)
    step("personal accounts refused, allowed, then refused again")
    return state


def check_operations(company, spare, state, planted):
    report = company.tokenveil("doctor").stdout.decode()
    if "ERROR" in report:
        raise SystemExit(f"doctor reports an error\n{report}")
    step("doctor finds nothing wrong")

    archive = company.tokenveil("backup", "--output", "-").stdout
    key = company.compose("exec", "-T", "tokenveil", "cat", "/data/master.key").stdout
    if key.strip() in archive:
        raise SystemExit("the backup holds the master key")
    write_key = ("--entrypoint", "sh", "tokenveil", "-c", "umask 077 && cat > /data/master.key")
    spare.compose("run", "--rm", "-T", *write_key, stdin=key)
    spare.compose("run", "--rm", "-T", "tokenveil", "restore", "-", stdin=archive)
    spare.compose("up", "-d", "--wait")
    spare.scenario("old_conversation", state)
    step("backup restored in an empty instance, old conversation readable")

    printed = company.logs() + spare.logs() + report
    leaked = [name for name, value in planted.items() if value in printed]
    if leaked or any(secret in printed for secret in state["secrets"]):
        raise SystemExit(f"real values in the server output: {leaked or 'a credential'}")
    step("no real value and no credential in the logs")


def check_unattended(instance, state):
    (instance.directory / "password").write_text(PASSWORD)
    connection = {"provider": "openai", "api_key": COMPANY_KEY, "name": "Company contract"}
    (instance.directory / "connection.json").write_text(json.dumps(connection))
    instance.compose("up", "-d", "--wait")
    instance.scenario("unattended", state)
    step("third instance installed from its configuration alone, first chat done")


def make_certificates(directory):
    """An authority, which the server is told to trust, and the certificate of the mock."""
    directory.mkdir()

    def certificate(name, *options):
        run(
            "openssl", "req", "-x509", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1",
            "-nodes", "-days", "2", "-subj", f"/CN=Test {name}", *options,
            "-keyout", directory / f"{name}.key", "-out", directory / f"{name}.pem",
        )

    certificate("authority")
    certificate(
        "provider", "-CA", directory / "authority.pem", "-CAkey", directory / "authority.key",
        "-addext", "basicConstraints=critical,CA:FALSE",
        "-addext", "subjectAltName=DNS:api.openai.com",
    )


def planted_values():
    """Fictitious. Put together here so that no scanner takes them for real."""
    return {
        "person": "Camille Delorme-Vasseur",
        "email": "camille.delorme@exemple-conseil.fr",
        "phone": "06 12 34 56 78",
        "iban": "FR76 3000 6000 0112 3456 7890 189",
        "address": "10.42.7.19",
        "key": "sk-" + "ant-api03-" + "Zq8" * 12,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--image", required=True)
    parser.add_argument("--keep", action="store_true", help="leave the containers running")
    options = parser.parse_args()
    planted = planted_values()
    with tempfile.TemporaryDirectory(prefix="tv-") as parent:
        make_certificates(Path(parent) / "provider")
        company = Installation(parent, "company", options.image)
        spare = Installation(parent, "spare", options.image)
        third = Installation(parent, "third", options.image, UNATTENDED)
        try:
            state = install_and_use(company, planted)
            check_operations(company, spare, state, planted)
            check_unattended(third, state)
        finally:
            if not options.keep:
                for installation in (company, spare, third):
                    installation.remove()
    step("accepted")


if __name__ == "__main__":
    START = time.monotonic()
    main()
