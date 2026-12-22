"""Writes the fixture used by the import tests, with the Python application.

Run inside its container, which has the dependencies:

    docker run --rm --network none -v "$PWD:/out" -e ANON_DB_PATH=/tmp/d/c.db \
        -e DATA=/tmp/d -e ANON_DB_KEY="$(printf '0%.0s' {1..32} | base64)" \
        -e WEBAPP_USERS=alice:alice-pass-1 tokenveil-tokenveil \
        python /out/generate_python_db.py

Every value is fictitious.
"""
import hashlib
import json
import os
import sqlite3

DATA = os.environ["DATA"]
for provider in ("CLAUDE", "OPENAI", "VERTEX"):
    os.environ[f"{provider}_ACCOUNTS_DIR"] = f"{DATA}/{provider.lower()}-accounts"

from tokenveil import claude_account, db, openai_account, vertex_account  # noqa: E402

db.init_db()
db.create_local_user("bruno", "bruno-pass-1", "user")
db.set_user_role("directory.user", "admin")
with db._conn() as c:
    # Accounts created before the iteration count was stored in the hash.
    salt = "00112233445566778899aabbccddeeff"
    digest = hashlib.pbkdf2_hmac("sha256", b"carla-pass-1", bytes.fromhex(salt), 200_000).hex()
    c.execute("INSERT INTO local_users VALUES ('carla', ?, 1700000000)", (f"pbkdf2${salt}${digest}",))
    c.execute("INSERT INTO conversations (title, created_at) VALUES ('orphan', 1700000000)")

conversation = db.create_conversation("Appel de Zoé Lebrun", "alice")
db.save_conversation_mapping(conversation, {
    "value_to_token": {"Zoé Lebrun": "<PERSON_1>", "ZOÉ LEBRUN": "<PERSON_1>",
                       "zoe@example.test": "<EMAIL_ADDRESS_1>", "Orion": "<_CODE_1>"},
    "token_to_value": {"<PERSON_1>": "Zoé Lebrun", "<EMAIL_ADDRESS_1>": "zoe@example.test",
                       "<_CODE_1>": "Orion"},
    "counters": {"PERSON": 1, "EMAIL_ADDRESS": 1, "_CODE": 1},
})
db.add_message(conversation, "user", "Écris à <PERSON_1> sur <EMAIL_ADDRESS_1>")
db.add_message(conversation, "assistant", "C'est noté pour <PERSON_1>.", provider="openai", model="gpt-5.1-mini")
db.set_conversation_favorite(conversation, True)

mapping = {
    "value_to_token": {"Max Morel": "<PERSON_1>"},
    "token_to_value": {"<PERSON_1>": "Max Morel"},
    "counters": {"PERSON": 1},
}
share = db.create_mapping_share("alice", "Partage", mapping, "Bonjour <PERSON_1>", None, True)
db.record_mapping_share_use(share, "bruno")
revoked = db.create_mapping_share("alice", None, mapping, "Bonjour <PERSON_1>", None, False)
db.revoke_mapping_share(revoked, "alice")
job = db.create_file_anon_job("bruno", ".txt", mapping)

db.add_custom_term("Projet Zéphyr", False, "PROJECT", created_by="alice", locked=True)
db.add_custom_term(r"REF-(?!0)\d+", True, "REF", created_by="bruno", scope_username="bruno")
db.set_disabled_entities(["LOCATION"])
db.set_setting("AUTH_BACKEND", "ldap")
db.set_setting("LDAP_SERVER", "ldap://ldap.example.test")
db.set_setting("LDAP_BIND_PASSWORD", "fictitious-bind")
db.create_ldap_tenant("Support", "cn=support,dc=example,dc=test", 5)
db.set_user_preferences("alice", {"language": "en"})
api_key, _ = db.create_api_key("alice", "CI", kind="api")
db.add_audit_event("alice", conversation, {"PERSON": 1, "EMAIL_ADDRESS": 1})

with open(openai_account._api_key_path("alice"), "wb") as f:
    f.write(openai_account._fernet.encrypt(b"fictitious-openai"))
claude_account._save_token("bruno", "fictitious-oauth")
with open(vertex_account._creds_path("alice"), "wb") as f:
    f.write(vertex_account._fernet.encrypt(json.dumps({
        "project_id": "p", "region": "r", "service_account": {"client_email": "svc@example.test"},
    }).encode()))



def parts(value):
    """The repository holds no secret-looking string, even a fictitious one:
    tests join the parts at run time."""
    return [value[i:i + 16] for i in range(0, len(value), 16)]


files = {}
for root, _, names in os.walk(DATA):
    for name in names:
        if name.endswith(".enc"):
            path = os.path.join(root, name)
            with open(path) as f:
                content = f.read()
            files[os.path.relpath(path, DATA)] = parts(content)

connection = sqlite3.connect(os.environ["ANON_DB_PATH"])
with open("/out/python_db.json", "w") as f:
    json.dump({
        "sql": list(connection.iterdump()),
        "files": files,
        "share": share,
        "job": job,
        "api_key": parts(api_key),
    }, f, ensure_ascii=False, indent=1)
