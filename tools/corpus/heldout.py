"""Held-out split: formats written independently from the engine.

Same contract as tune.py: each function yields (lang, annotated text) pairs.
Whoever develops the engine must not read the templates below, otherwise the
split stops measuring how the engine generalises.
"""
import base64
import html
import json
import quopri
import string
import unicodedata
import urllib.parse

from tools.corpus.model import K, S
from tools.corpus.values import B64, LOWER, URLSAFE, b64, grouped, grouped_nir, luhn_digit

UPPER = string.ascii_uppercase
quote = urllib.parse.quote

POOLS = {
    "first": [
        "Rose", "Marine", "Pierre", "Grace", "Mark", "Violette", "Clément", "Constant", "Désiré", "Faith",
        "Prudence", "Victoire", "Blanche", "Jasper", "Marie-Ange", "Jean-Christophe", "Anne-Sophie", "Pierre-Yves",
        "Zoé", "Loïc", "Gaëlle", "Noémie", "Thérèse", "François", "Françoise", "Édouard", "Maxence", "Solène",
        "Tiphaine", "Morgane", "Ewen", "Maïwenn", "Youssef", "Khadija", "Abdelkader", "Samira", "Mamadou", "Awa",
        "Kwame", "Chidinma", "Nguyệt", "Haruka", "Wei-Ling", "Min-jun", "Rajesh", "Deepika", "Iñigo", "Concepción",
        "João", "Beatriz", "Matteo", "Chiara", "Jürgen", "Anneliese", "Zbigniew", "Małgorzata", "Dragoslav", "Svetlana",
        "Niamh", "Angus", "Beauregard", "Philippa",
    ],
    "last": [
        "Boucher", "Chevalier", "Berger", "Legrand", "Fontaine", "Forestier", "Stone", "Baker", "Young", "Masson",
        "Poisson", "Lenoir", "Charpentier", "Rivière", "Da Silva", "de La Tour", "d'Almeida", "Ben Salah", "Al-Rashid",
        "von Reichenau", "Saint-Aubin", "Le Bihan", "Kerguelen", "Prigent", "Garcia-Moreno", "Echeverría", "Etxeberria",
        "Gonçalves", "Bianchi", "Esposito", "Schröder", "Weiß", "Zimmermann", "Nowakowski", "Szczepański", "Dvořák",
        "Horváth", "Ionescu", "Petrović", "Sokolova", "Karamanlis", "Demirtaş", "Boukhari", "Cheikh", "Touré", "Keïta",
        "Coulibaly", "Okonkwo", "Mensah", "Chatterjee", "Venkataraman", "Takahashi", "Phạm", "Zhang", "Nakamura",
        "Gallagher", "McAllister", "Featherstonehaugh", "Thibodeaux", "Vandenbroucke", "Hägglund", "Duquesnoy",
    ],
    "words": ["larkspur", "quarry", "tramontane", "obsidian", "marlin", "saffron", "tundra", "kestrel", "monsoon", "basalt"],
}


# --- local value factories ---------------------------------------------------------
def slug(text: str) -> str:
    """ASCII lowercase form of a name, as used in logins and addresses."""
    folded = unicodedata.normalize("NFD", text.lower().replace("ß", "ss").replace("ł", "l"))
    return "".join(c for c in folded if c in LOWER)


def person(v):
    """(first, last, e-mail built from the name)"""
    first, last = v.first(), v.last()
    return first, last, f"{slug(first)}.{slug(last)}@{v.word()}-{v.chars(3, LOWER)}.com"


def odd_password(v, extra: str) -> str:
    """Password carrying characters that break naive tokenisation."""
    return f"{v.chars(4)}{extra}{v.chars(4)}{v.pick('!%*+')}{v.digits(2)}"


def iban(v, country: str, bban: str) -> str:
    numeric = "".join(str(int(c, 36)) for c in bban + country + "00")
    return f"{country}{98 - int(numeric) % 97:02d}{bban}"


def bban_be(v) -> str:
    body = v.digits(10)
    return f"{body}{int(body) % 97 or 97:02d}"


def weighted(body: str, weights) -> int:
    return sum(int(c) * w for c, w in zip(body, weights))


def bsn_nl(v) -> str:
    while True:
        body = v.digits(8)
        check = weighted(body, range(9, 1, -1)) % 11
        if check < 10 and body[0] != "0":
            return f"{body}{check}"


def nhs_uk(v) -> str:
    while True:
        body = v.pick("4679") + v.digits(8)
        check = 11 - weighted(body, range(10, 1, -1)) % 11
        if check != 10:
            return f"{body[:3]} {body[3:6]} {body[6:]}{check % 11}"


def pesel_pl(v) -> str:
    body = f"{v.int(50, 99)}{v.int(1, 12):02d}{v.int(1, 28):02d}{v.digits(4)}"
    return f"{body}{-weighted(body, (1, 3, 7, 9, 1, 3, 7, 9, 1, 3)) % 10}"


def cpf_br(v) -> str:
    body = v.digits(9)
    for start in (10, 11):
        body += str(weighted(body, range(start, 1, -1)) * 10 % 11 % 10)
    return f"{body[:3]}.{body[3:6]}.{body[6:9]}-{body[9:]}"


def codice_fiscale(v) -> str:
    odd = dict(zip(string.digits + UPPER, (1, 0, 5, 7, 9, 13, 15, 17, 19, 21, 1, 0, 5, 7, 9, 13, 15, 17, 19, 21, 2, 4, 18,
                                          20, 11, 3, 6, 8, 12, 14, 16, 10, 22, 25, 24, 23)))
    body = (f"{v.chars(6, 'BCDFGLMNPRSTV')}{v.int(50, 99)}{v.pick('ABCDEHLMPRST')}{v.int(1, 28):02d}"
            f"{v.pick('ABCDEFGHL')}{v.int(101, 899)}")
    total = sum(odd[c] if i % 2 == 0 else int(c) if c.isdigit() else ord(c) - 65 for i, c in enumerate(body))
    return body + UPPER[total % 26]


def personnummer_se(v) -> str:
    body = f"{v.int(50, 99)}{v.int(1, 12):02d}{v.int(1, 28):02d}{v.digits(3)}"
    return f"{body[:6]}-{body[6:]}{luhn_digit(body)}"


def amex(v) -> str:
    body = "37" + v.digits(12)
    full = body + luhn_digit(body)
    return f"{full[:4]} {full[4:10]} {full[10:]}"


def plate_fr(v) -> str:
    letters = "ABCDEFGHJKLMNPQRSTVWXYZ"
    return f"{v.chars(2, letters)}-{v.int(100, 999)}-{v.chars(2, letters)}"


def dms(v, degrees: int) -> str:
    return f"{degrees}°{v.int(10, 59)}'{v.int(10, 59)}.{v.digits(1)}\""


def b64url(raw: str) -> str:
    return base64.urlsafe_b64encode(raw.encode()).decode().rstrip("=")


def escaped(text: str, template: str) -> str:
    """Every character of `text` written with a numeric escape template."""
    return "".join(template.format(ord(c)) for c in text)


# --- secrets: infrastructure files -------------------------------------------------
def secrets_containers(v):
    yield "en", (f"services:\n  db:\n    {K('image: mariadb:11.4')}\n    environment:\n      - MARIADB_ROOT_PASSWORD={S(v.password())}\n"
                 f"      - {K('MARIADB_DATABASE=inventory')}\n    {K('restart: unless-stopped')}")
    yield "en", f"    command: [\"redis-server\", \"--requirepass\", \"{S(v.token(22))}\", {K('"--appendonly"')}, \"yes\"]"
    yield "en", (f"    labels:\n      - \"traefik.http.middlewares.auth.basicauth.users=ops:"
                 f"{S('$$apr1$$' + v.chars(8) + '$$' + v.chars(22))}\"\n      - {K('"traefik.enable=true"')}")
    yield "en", (f"    healthcheck:\n      test: mysqladmin ping -uroot -p{S(v.password_plain())} {K('--silent')}\n"
                 f"      {K('interval: 10s')}")
    yield "fr", (f"{K('# copié depuis la prod, à nettoyer')}\nx-env: &env\n  KEYCLOAK_ADMIN: admin\n"
                 f"  KEYCLOAK_ADMIN_PASSWORD: \"{S(odd_password(v, '$$'))}\"")
    yield "en", (f"{K('apiVersion: v1')}\n{K('kind: Secret')}\nmetadata:\n  name: api-keys\nstringData:\n"
                 f"  STRIPE_KEY: {S(v.secret('stripe'))}\n{K('type: Opaque')}")
    yield "en", f"kubectl create secret generic db --from-literal=password='{S(v.password())}' {K('--dry-run=client -o yaml')}"
    yield "en", (f"users:\n- name: ci\n  user:\n    client-key-data: {S(b64(v.pem()))}\n{K('current-context: staging')}")
    dockerconfig = json.dumps({"auths": {"registry.example.com": {"auth": b64("robot:" + v.password())}}})
    yield "en", f"data:\n  .dockerconfigjson: {S(b64(dockerconfig))}\n{K('type: kubernetes.io/dockerconfigjson')}"
    yield "en", f"kubeadm join cluster.example.com:6443 --token {S(v.chars(6, LOWER) + '.' + v.chars(16, LOWER))} {K('--v=5')}"


def secrets_iac(v):
    yield "en", (f"provider \"aws\" {{\n  {K('region     = "us-east-2"')}\n  access_key = \"{S(v.secret('aws_access'))}\"\n"
                 f"  secret_key = \"{S(v.chars(40, B64))}\"\n}}")
    yield "en", (f"[web]\nnode1 ansible_host={S(v.ip_private())} ansible_user=deploy ansible_ssh_pass={S(v.password_plain())} "
                 f"{K('ansible_port=22')}")
    yield "en", (f"- name: create account\n  mysql_user:\n    name: reporting\n    password: \"{S(v.password())}\"\n"
                 f"    {K('state: present')}")
    yield "en", f"vault_become_pass: !unsafe '{S(odd_password(v, '{%'))}'\n{K('ansible_python_interpreter: /usr/bin/python3')}"
    yield "en", (f"#cloud-config\nchpasswd:\n  {K('expire: false')}\n  users:\n    - name: ubuntu\n      password: {S(v.password_plain())}\n"
                 f"{K('package_update: true')}")


def secrets_ci_logs(v):
    stamp = f"2026-03-{v.int(10, 28)}T09:14:{v.int(10, 59)}.1234567Z"
    yield "en", (f"{K(stamp + ' ##[group]Run ./deploy.sh')}\n{stamp} env:\n"
                 f"{stamp}   DEPLOY_TOKEN: {S(v.secret('github_app'))}\n{K('##[endgroup]')}")
    yield "en", f"{K('+ set -x')}\n+ docker login -u robot -p {S(v.secret('dockerhub'))}\n{K('Login Succeeded')}"
    yield "en", (f"remote: {K('Repository not found.')}\nfatal: "
                 f"https://oauth2:{S(v.secret('gitlab'))}@gitlab.example.com/group/app.git/")
    yield "en", (f"{K('Step 4/11 : ARG NPM_TOKEN')}\n ---> Running in {v.hex(12)}\nNPM_TOKEN={S(v.secret('npm'))}\n"
                 f"{K('npm ERR! code E401')}")
    yield "fr", (f"{K("Le job échoue à l'étape de publication :")}\n"
                 f"twine upload -u __token__ -p {S(v.secret('pypi'))} {K('dist/*')}")


def secrets_dotfiles(v):
    yield "en", f"machine git.example.com\n  login bot\n  password {S(v.token(26))}\n{K('# end of .netrc')}"
    yield "en", f"db.example.com:5432:warehouse:etl:{S(v.password_plain())}"
    yield "en", (f"[default]\naws_access_key_id = {S(v.secret('aws_access'))}\naws_secret_access_key = {S(v.chars(40, B64))}\n"
                 f"{K('output = json')}")
    yield "en", f"//sql01/share /mnt/share cifs username=backup,password={S(v.password_plain())},{K('vers=3.0,_netdev 0 0')}"
    yield "en", (f"[Interface]\nPrivateKey = {S(v.chars(42, B64) + 'A=')}\n{K('ListenPort = 51820')}\n[Peer]\n"
                 f"PresharedKey = {S(v.chars(42, B64) + 'E=')}\n{K('PersistentKeepalive = 25')}")


def secrets_app_config(v):
    yield "en", (f"<connectionStrings>\n  <add name=\"Main\" connectionString=\"Data Source=sql.example.com;Initial Catalog=Crm;"
                 f"User Id=crm;Pwd={S(v.password_plain())};{K('MultipleActiveResultSets=True')}\" />\n</connectionStrings>")
    yield "en", (f"{{\n  \"Logging\": {{{K('"LogLevel"')}: {{\"Default\": \"Warning\"}}}},\n"
                 f"  \"Jwt\": {{\"Issuer\": \"example\", \"SigningKey\": \"{S(v.token(44))}\"}}\n}}")
    yield "en", (f"{K('server.port=8081')}\nspring.mail.password = "
                 f"{S(v.chars(4, LOWER) + ' ' + v.chars(4, LOWER) + ' ' + v.chars(4, LOWER) + ' ' + v.chars(4, LOWER))}")
    yield "en", (f"<machineKey validationKey=\"{S(v.hex(64).upper())}\" decryptionKey=\"{S(v.hex(48).upper())}\" "
                 f"{K('validation="SHA1"')} />")
    yield "en", (f"define( 'AUTH_SALT', '{S(v.chars(16) + '|}+' + v.chars(12) + ' ;&' + v.chars(14))}' );\n{K("$table_prefix = "
                 f"'wp_';")}")


def secrets_shell_and_sql(v):
    yield "en", f"  501  {K('git status')}\n  502  export OPENAI_API_KEY={S(v.secret('openai'))}\n  503  {K('python3 run.py')}"
    yield "en", f"PS C:\\> $cred = ConvertTo-SecureString \"{S(v.password())}\" {K('-AsPlainText -Force')}"
    yield "en", f"net use Z: \\\\files\\share /user:CORP\\backup {S(v.password_plain())} {K('/persistent:yes')}"
    yield "en", f"echo '{S(v.password())}' | sudo -S {K('systemctl reload nginx')}"
    yield "en", f"{K('RUN useradd -m app')} && echo 'app:{S(v.password_plain())}' | chpasswd"
    yield "en", (f"curl --request POST {K('--url https://api.example.com/v2/jobs')} \\\n"
                 f"  --header 'x-auth-token: {S(v.token(36))}' \\\n  {K('--data \'{"limit":10}\'')}")
    yield "en", f"ALTER ROLE reporting WITH LOGIN ENCRYPTED PASSWORD '{S(v.password())}' {K("VALID UNTIL 'infinity'")};"
    yield "en", f"{K('CREATE LOGIN etl')} WITH PASSWORD = N'{S(v.password())}', {K('CHECK_POLICY = OFF')};"
    yield "en", f"UPDATE settings SET value = '{S(v.secret('sendgrid'))}' WHERE name = 'mailer_api_key'; {K('-- 1 row affected')}"
    yield "en", f"CREATE DATABASE LINK legacy CONNECT TO etl IDENTIFIED BY \"{S(v.password())}\" {K("USING 'ORCL'")};"


def secrets_network_gear(v):
    yield "en", (f"{K('interface Vlan20')}\n!\nenable secret 5 {S('$1$' + v.chars(4) + '$' + v.chars(22))}\n"
                 f"{K('no ip http server')}")
    yield "en", f"username netops privilege 15 password 7 {S(v.hex(22).upper())}\n{K('service timestamps log datetime msec')}"
    yield "en", f"snmp-server community {S(v.chars(5, LOWER) + v.digits(4))} RO\n{K('spanning-tree mode rapid-pvst')}"
    yield "en", f"crypto isakmp key {S(v.token(18))} address {S(v.ip())}\n{K('crypto isakmp policy 10')}"
    yield "en", (f"{K('config vpn ipsec phase1-interface')}\n    edit \"branch\"\n        set psksecret {S(v.password())}\n"
                 f"    {K('next')}")


def secrets_protocols(v):
    yield "en", (f"{K('POST /v1/charges HTTP/1.1')}\nHost: api.example.com\nAuthorization: Basic {S(b64(v.secret('stripe') + ':'))}\n"
                 f"{K('Content-Type: application/x-www-form-urlencoded')}")
    yield "en", (f"{{\"headers\": [{{\"name\": \"cookie\", \"value\": \"_ga=GA1.1; connect.sid={S('s%3A' + v.token(32) + '.' + v.token(40))}\"}}, "
                 f"{{{K('"name": "accept-language"')}, \"value\": \"en\"}}]}}")
    yield "en", (f"\"auth\": {{\"type\": \"bearer\", \"bearer\": [{{\"key\": \"token\", \"value\": \"{S(v.jwt())}\", \"type\": \"string\"}}]}}, "
                 f"{K('"method": "GET"')}")
    yield "en", (f"https://files.s3.amazonaws.com/export.zip?{K('X-Amz-Algorithm=AWS4-HMAC-SHA256')}&{K('X-Amz-Expires=3600')}"
                 f"&X-Amz-Signature={S(v.hex(64))}")
    yield "en", f"https://store.blob.core.windows.net/dumps/a.bak?{K('sv=2023-11-03&sp=r')}&sig={S(quote(v.chars(43, B64) + '=', safe=''))}"
    yield "en", f"https://discord.com/api/webhooks/{S(v.digits(18) + '/' + v.chars(68, URLSAFE))}"
    yield "en", f"https://outlook.office.com/webhook/{S(v.uuid() + '@' + v.uuid() + '/IncomingWebhook/' + v.hex(32) + '/' + v.uuid())}"
    yield "en", f"reset link: https://app.example.com/password/reset/{S(v.hex(60))} {K('expires in 30 minutes')}"
    yield "en", (f"{K('S: 250-AUTH LOGIN PLAIN')}\nC: AUTH LOGIN\nS: 334 VXNlcm5hbWU6\nC: {S(b64(v.email()))}\nS: 334 UGFzc3dvcmQ6\n"
                 f"C: {S(b64(v.password()))}\n{K('S: 235 2.7.0 Authentication successful')}")
    yield "en", (f"C: AUTH PLAIN {S(b64(chr(0) + 'relay' + chr(0) + v.password()))}\n"
                 f"{K('S: 535 5.7.8 Error: authentication failed')}")
    yield "en", f"{K('* OK IMAP4rev1 ready')}\na1 LOGIN {S(v.email())} \"{S(v.password())}\"\n{K('a1 NO [AUTHENTICATIONFAILED]')}"
    yield "en", (f"{K('220 FTP server ready')}\nUSER upload\n{K('331 Password required')}\nPASS {S(v.password_plain())}\n"
                 f"{K('230 Login successful')}")


# --- secrets: human writing --------------------------------------------------------
def secrets_prose_fr(v):
    yield "fr", f"{K('Pour te connecter à la recette, tape')} {S(v.password())} {K('quand on te demande le mot de passe.')}"
    yield "fr", f"{K('Le nouveau mot de passe du NAS ?')} {S(v.password())}, {K('tout attaché, sans espace')}"
    yield "fr", f"Code d'accès de l'immeuble : {S(v.digits(4) + v.pick('AB'))}, {K('troisième étage à gauche')}"
    yield "fr", f"{K('login admin, mot de passe')} « {S(v.password())} » {K('(avec la majuscule)')}"
    yield "fr", f"{K('mon mot de passe a toujours été')} {S(v.chars(6, LOWER) + v.digits(4))} {K('et là il est refusé')}"
    yield "fr", (f"{K('CR réunion infra : le compte de service passe de')} {S(v.password())} {K('à')} {S(v.password())}, "
                 f"{K('mot de passe à changer partout')}")
    yield "fr", f"{K("La clé wifi invité est affichée à l'accueil, c'est")} {S(v.password_plain())}."
    yield "fr", f"{K('phrase de passe de la clé SSH :')} {S('cheval-' + v.word() + '-agrafe-' + v.digits(3))}"


def secrets_prose_en(v):
    yield "en", f"{K('hey, can you log in with')} {S(v.password())}? {K('that is the shared password until friday')}"
    yield "en", f"{K('Password is the usual one,')} {S(v.password())}, {K('but with a capital letter this time.')}"
    yield "en", f"{K('The passphrase for the backup archive reads')} \"{S('correct ' + v.word() + ' battery ' + v.digits(2))}\"."
    yield "en", f"{K('door code')} {S(v.digits(5))}#, {K('alarm code')} {S(v.digits(4))}"
    yield "en", f"{K('Your one-time verification code is')} {S(v.digits(6))}. {K('Do not share it.')}"
    yield "en", f"{K('I keep getting a 401 with this key, what is wrong?')} {S(v.secret('anthropic'))}"
    yield "en", f"{K('action item: revoke')} {S(v.secret('slack_app'))} {K('before the release')}"
    yield "en", (f"{K('recovery codes:')} {S(v.hex(5) + '-' + v.hex(5))} {S(v.hex(5) + '-' + v.hex(5))} "
                 f"{S(v.hex(5) + '-' + v.hex(5))}")


def secrets_awkward(v):
    yield "en", f"password: \"{S(v.chars(4) + chr(92) + chr(34) + v.chars(5) + chr(92) * 2 + v.digits(2))}\""
    yield "en", f"DB_PASS='{S(odd_password(v, ' ; '))}'\n{K('DB_PORT=5432')}"
    yield "en", f"<password>{S(html.escape(odd_password(v, '<&>')))}</password>"
    yield "en", f"mysql://root:{S(quote(odd_password(v, '/@:?'), safe=''))}@127.0.0.1/{K('wiki')}"
    yield "en", f"password={S(odd_password(v, '=='))}\n{K('timeout=30')}"
    yield "fr", f"mot de passe : {S(odd_password(v, 'é€ù'))}"


def secrets_wrapped(v):
    jwt, key, pat = v.jwt(), v.secret("anthropic"), v.secret("github_fine_grained")
    yield "en", f"Authorization: Bearer {S(jwt[:60])}\n {S(jwt[60:])}"
    yield "en", f"API_KEY=\"{S(key[:50])}\" \\\n  \"{S(key[50:])}\""
    yield "en", f"token: >-\n  {S(pat[:30])}\n  {S(pat[30:])}\n{K('retries: 3')}"
    yield "en", f"const secret = '{S(v.chars(24))}' +\n  '{S(v.chars(24))}';"
    body = [v.chars(64, B64) for _ in range(3)]
    yield "en", (f"PuTTY-User-Key-File-3: ssh-ed25519\n{K('Encryption: none')}\nPrivate-Lines: 3\n" + "\n".join(map(S, body))
                 + f"\nPrivate-MAC: {v.hex(64)}")
    yield "en", f"{K('age key, generated today')}\n{S('AGE-SECRET-' + 'KEY-1' + v.chars(58, 'QPZRY9X8GF2TVDW0S3JN54KHCE6MUA7L'))}"


# --- encodings ---------------------------------------------------------------------
def encoding_transport(v):
    _, _, mail = person(v)
    name, phone, password = v.name(), v.phone_fr_intl(), v.password()
    yield "en", f"GET /invite?{K('lang=en')}&to={S(quote(mail, safe=''))}&cc={S(quote(v.email(), safe=''))} HTTP/1.1"
    yield "en", f"https://sso.example.com/login?next=%2Fprofile%3Fphone%3D{S(quote(quote(phone, safe=''), safe=''))}"
    yield "en", f"{K('state=')}{S(b64url(json.dumps({'email': mail, 'tel': phone})))}"
    yield "en", (f"{K('Content-Transfer-Encoding: base64')}\n\n"
                 f"{S(b64('Hello, the password is ' + password + ' and my mail is ' + mail))}")
    wrapped = quopri.encodestring(f"Née {name}".encode()).decode().split(" ", 1)
    yield "fr", f"{K('Content-Transfer-Encoding: quoted-printable')}\n\n{wrapped[0]} {S(wrapped[1])}"
    yield "en", f"{K('hexdump:')} {S(mail.encode().hex())}"
    yield "en", f"{K('SELECT * FROM t WHERE c =')} 0x{S(('pwd=' + password).encode().hex().upper())};"


def encoding_markup(v):
    first, last, mail = person(v)
    ip, password = v.ip_private(), v.password()
    inner = json.dumps({"user": {"mail": "@M@", "password": "@P@"}})
    nested = json.dumps({"event": "signup", "body": json.dumps({"raw": inner})})
    yield "en", nested.replace("@M@", S(mail)).replace("@P@", S(v.password_plain()))
    yield "en", f"<p>{S(escaped(mail, '&#{};'))}</p>{K('<br/>')}"
    yield "en", f"<a href=\"mailto:{S(escaped(mail, '&#x{:x};'))}\">{K('write to us')}</a>"
    yield "en", f"{{\"host\": \"{S(escaped(ip, chr(92) + 'u{:04x}'))}\"}}"
    yield "fr", f"{{\"prenom\": \"{S(json.dumps(first)[1:-1])}\", \"nom\": \"{S(json.dumps(last)[1:-1])}\"}}"
    yield "en", f"printf '{S(escaped(password, chr(92) + 'x{:02x}'))}' {K('# login password, hex escaped')}"


def encoding_unicode(v):
    _, _, mail = person(v)
    ip, card, phone = v.ip_private(), v.card(), v.phone_fr("")
    cyrillic = str.maketrans({"a": chr(0x430), "c": chr(0x441), "e": chr(0x435), "o": chr(0x43E), "p": chr(0x440)})
    fullwidth = {ord(c): ord(c) + 0xFEE0 for c in string.digits}
    yield "en", f"{K('contact')} {S(mail.translate(cyrillic))} {K('for access')}"
    yield "en", f"{K('card')} {S(card.translate(fullwidth))}"
    yield "fr", f"{K('rappelle moi au')} {S(chr(0x200B).join(phone))}"
    yield "en", f"{K('server')} {S(ip.replace('.', chr(0x2024)))} {K('is down')}"
    yield "fr", f"IBAN{chr(0xA0)}: {S(chr(0xFEFF).join(grouped(v.iban_fr()).split(' ')))}"
    yield "en", f"{K('ssn')} {S(v.ssn_us().replace('-', chr(0x2013)))}"


# --- identity in prose -------------------------------------------------------------
def identity_prose_fr(v):
    first, last = v.first(), v.last()
    yield "fr", f"{K('Tu peux voir avec')} {S(v.first())} {K('si la recette est finie ?')}"
    yield "fr", (f"{K('Compte rendu du comité de pilotage.')} Présents : {S(v.name())}, {S(v.name())}, {S(v.name())}. "
                 f"{K('Excusé :')} {S(v.name())}.")
    yield "fr", f"{S(f'{first} {last}')} {K('a posé ses congés, puis')} {S(first)} {K('a annulé la demande ce matin.')}"
    yield "fr", f"{K('le badge de')} {S(f'{slug(v.first())} {slug(v.last())}')} {K('ne marche plus depuis lundi')}"
    yield "fr", f"Maître {S(v.last())} {K('représente la partie adverse devant le tribunal.')}"
    yield "fr", f"Le Dr {S(v.last())} {K('a prescrit un arrêt de travail de trois jours à')} {S(v.name())}."
    yield "fr", (f"{K('Entretien annuel :')} {S(v.last().upper())} {S(v.first())}, "
                 f"{K('objectifs atteints, augmentation refusée.')}")
    yield "fr", f"{K('Vu avec')} {S(v.first()[0] + '. ' + v.last())} {K('en fin de journée, on valide le devis.')}"


def identity_prose_en(v):
    first, last = v.first(), v.last()
    yield "en", f"{K('Can you ask')} {S(v.first())} {K('whether the invoice was paid?')}"
    yield "en", (f"{K('Attendees:')} {S(v.name())}; {S(v.name())}; {S(v.name())}\n"
                 f"{K('Decision: postpone the rollout by two weeks.')}")
    yield "en", f"{S(f'{first} {last}')} {K('resigned on Friday.')} {S(last)}'s {K('laptop must be wiped.')}"
    yield "en", f"{K('i spoke to')} {S(v.name().lower())} {K('and the lease is terminated')}"
    yield "en", f"{K('Performance review for')} {S(v.name())}: {K('below expectations, final written warning.')}"
    yield "en", f"{K('Thanks,')}\n{S(v.first())}\n\n{S(v.name())} | {K('Senior Accountant')} | {S(v.phone_uk())}"
    yield "en", f"{K('Emergency contact:')} {S(v.name())} ({K('spouse')}), {S(v.phone_us())}"


def identity_case_files(v):
    yield "fr", (f"{K("COMPTE RENDU D'HOSPITALISATION")}\nPatiente : {S(v.name())}, née le {S(v.date('{d:02d}.{m:02d}.{y}'))}\n"
                 f"N° sécurité sociale : {S(grouped_nir(v.nir()))}\n{K("Sortie prévue demain, contrôle dans un mois")}")
    yield "en", (f"{K('Discharge summary')}\nPt: {S(v.name())}   DOB {S(v.date('{d} {en} {y}'))}   NHS No: {S(nhs_uk(v))}\n"
                 f"{K('Follow-up in six weeks')}")
    yield "fr", (f"{K('CONTRAT DE TRAVAIL')}\nEntre la société et {S(v.name())}, demeurant {S(v.address_fr())}, {S('35000 Rennes')},\n"
                 f"{K('il a été convenu ce qui suit.')}")
    yield "fr", f"{K('Solde de tout compte')} : {S(v.name())}, matricule {S('M' + v.digits(6))}, {K('sortie des effectifs')}"
    yield "en", (f"{K('Onboarding form')}\nLegal name: {S(v.name())}\nSSN: {S(v.ssn_us())}\nBank account: {S(v.digits(10))}\n"
                 f"{K('Start: next Monday')}")
    first, last, mail = person(v)
    yield "en", (f"{K('Ticket 48213: cannot reset password')}\nReporter: {S(f'{first} {last}')} ({S(mail)})\nUsername: {S(v.login())}\n"
                 f"{K('Browser: Firefox 128')}")
    yield "fr", (f"{K('Bonjour, ma box ne synchronise plus.')} Ligne {S(v.phone_fr('.'))}, titulaire {S(v.name())}, "
                 f"{K('référence client')} {S('CL' + v.digits(8))}.")
    yield "en", (f"{K('[chat] agent: can you confirm your details?')}\n"
                 f"[chat] customer: {S(v.name().lower())}, {S(v.date('{m}/{d}/{y}'))}, {S(v.address_en())}")
    yield "fr", f"{K('Objet : changement de RIB')}\nMerci de verser mon salaire sur {S(grouped(v.iban_fr()))}.\n{S(v.first())}"


def identity_records(v):
    first, last, mail = person(v)
    yield "en", (f"BEGIN:VCARD\n{K('VERSION:3.0')}\nN:{S(last)};{S(first)};;;\nFN:{S(f'{first} {last}')}\n"
                 f"TEL;TYPE=CELL:{S(v.phone_fr_intl(''))}\nEMAIL:{S(mail)}\nEND:VCARD")
    yield "en", (f"BEGIN:VEVENT\n{K('DTSTART:20260312T090000Z')}\nORGANIZER;CN={S(v.name())}:mailto:{S(v.email())}\n"
                 f"ATTENDEE;CN=\"{S(v.name())}\";PARTSTAT=ACCEPTED:mailto:{S(v.email())}\n{K('END:VEVENT')}")
    yield "en", (f"dn: uid={S(slug(first) + slug(last)[:3])},ou=people,dc=example,dc=com\n{K('objectClass: inetOrgPerson')}\n"
                 f"sn: {S(last)}\ngivenName: {S(first)}\nmail: {S(mail)}")
    yield "fr", (f"<Assure><Nom>{S(v.last())}</Nom><Prenom>{S(v.first())}</Prenom>"
                 f"<DateNaissance>{S(v.date('{y}-{m:02d}-{d:02d}'))}</DateNaissance>{K('<Actif>true</Actif>')}</Assure>")
    yield "en", f"{K('passport MRZ')}\n{S('P<UTO' + slug(last).upper() + '<<' + slug(first).upper() + '<' * 10)}"


def identity_paths_and_logins(v):
    login = v.login()
    yield "en", f"{K('fatal: could not open')} '/Users/{S(login)}/Library/Caches/pip': {K('Permission denied')}"
    yield "en", f"uid=1001({S(login)}) gid=1001({S(login)}) {K('groups=27(sudo),999(docker)')}"
    yield "en", f"file:///C:/Users/{S(slug(v.first()) + '.' + slug(v.last()))}/AppData/Local/Temp/{K('setup.log')}"
    yield "en", f"scp {K('./dist.tar.gz')} {S(login)}@{S(v.ip())}:/var/www/{K('releases')}"


# --- identity: formatted values ----------------------------------------------------
def identity_birth_dates(v):
    yield "fr", f"{K("Elle souffle ses bougies aujourd'hui, elle est née un")} {S(v.date('{d} {fr} {y}'))}."
    yield "fr", f"{S(v.name())} (né le {S(v.date('{d:02d}-{m:02d}-{y}'))}) {K('demande un duplicata')}"
    yield "en", f"{{\"dob\":\"{S(v.date('{y}{m:02d}{d:02d}'))}\",{K('"verified":false')}}}"
    yield "en", f"{K('Birthday:')} {S(v.date('{en} {d}, {y}'))}"


def identity_addresses(v):
    yield "fr", (f"{K('Adresse de facturation :')}\n{S(v.name())}\n{S(f'{v.int(2, 99)} bis, rue de la Liberté')}\n"
                 f"{S('44000 Nantes')}")
    yield "en", (f"{K('Deliver to')} {S(f'{v.int(100, 9900)} Elm Street, Apt {v.int(1, 40)}B, Springfield, IL 62704')} "
                 f"{K('before noon')}")
    yield "en", f"{K('lives at')} {S(f'Flat {v.int(1, 60)}, {v.int(2, 200)} Camden Road, London NW1 9{v.chars(2, UPPER)}')}"
    yield "en", f"Anschrift: {S(f'Lindenstraße {v.int(1, 150)}, 10969 Berlin')}"
    yield "en", f"Domicilio: {S(f'Calle de Alcalá {v.int(1, 300)}, 28009 Madrid')}"
    yield "en", f"{{\"lat\": {S(f'48.{v.digits(6)}')}, \"lng\": {S(f'2.{v.digits(6)}')}, \"label\": \"{K('home')}\"}}"
    yield "en", (f"{K('photo taken at')} "
                 f"{S(dms(v, 48) + 'N ' + dms(v, 2) + 'E')}")


def identity_phones(v):
    yield "fr", f"{K('appelle la standardiste au')} {S('01' + ''.join('.' + v.digits(2) for _ in range(4)))}"
    yield "fr", f"{K('Numéro belge :')} {S('+32 47' + v.digits(1) + ' ' + grouped(v.digits(6), 2))}"
    yield "fr", f"{K('natel')} {S('+41 79 ' + v.digits(3) + ' ' + grouped(v.digits(4), 2))}"
    yield "en", f"{K('WhatsApp me on')} {S('0044 (0) 7' + v.digits(3) + ' ' + v.digits(6))}"
    yield "en", f"{K('Call')} {S('+34 6' + v.digits(2) + ' ' + grouped(v.digits(6), 3))} {K('after six')}"
    yield "en", f"{K('Telefon:')} {S('0171/' + v.digits(7))}"
    yield "en", f"{K('reach her at')} {S('+55 (11) 9' + v.digits(4) + '-' + v.digits(4))}"


def identity_documents(v):
    yield "en", f"codice fiscale {S(codice_fiscale(v))}, {K('verificato')}"
    yield "en", f"{K('BSN:')} {S(bsn_nl(v))}"
    yield "en", f"PESEL {S(pesel_pl(v))} {K('matched')}"
    yield "en", f"CPF {S(cpf_br(v))}"
    yield "en", f"{K('personnummer')} {S(personnummer_se(v))}"
    sin = v.pick("1234567") + v.digits(7)
    yield "en", f"{K('Social Insurance Number')} {S(grouped(sin + luhn_digit(sin), 3))}"
    yield "fr", f"NIR du salarié : {S(v.nir()[:13])} {K('(clé manquante)')}"
    yield "en", f"{K('passport number')} {S(v.pick('CFGHJK') + v.digits(8))}, {K('expires next year')}"
    yield "fr", f"{K('Le véhicule immatriculé')} {S(plate_fr(v))} {K('est garé sur une place réservée.')}"
    yield "en", (f"{K('licence plate')} {S(v.chars(2, 'BCDFGH') + v.digits(2) + ' ' + v.chars(3, 'BCDFGHJK'))} "
                 f"{K('seen at gate 2')}")
    imei = "35" + v.digits(12)
    yield "en", f"IMEI {S(imei + luhn_digit(imei))} {K('reported stolen')}"


def identity_financial(v):
    yield "en", f"{K('Pay into')} {S(grouped(iban(v, 'ES', v.digits(20))))} {K('by Friday')}"
    yield "en", f"IBAN: {S(iban(v, 'GB', 'NWBK' + v.digits(14)))}"
    yield "fr", f"{K('compte belge')} {S(grouped(iban(v, 'BE', bban_be(v))))}"
    yield "en", f"iban={S(iban(v, 'NL', 'ABNA' + v.digits(10)).lower())}&{K('currency=EUR')}"
    yield "en", f"{K('Amex')} {S(amex(v))} {K('was refused')}"
    yield "en", f"{{\"number\":\"{S(v.card())}\",\"exp_month\":4,\"cvc\":\"{S(v.digits(3))}\"}}"
    yield "en", f"{K('sort code')} {S(grouped(v.digits(6), 2, '-'))} {K('account number')} {S(v.digits(8))}"


# --- composite documents -----------------------------------------------------------
def composite_tables(v):
    people = [person(v) for _ in range(3)]
    body = "\n".join(f"{i}\t{S(f)}\t{S(l)}\t{S(m)}\t{K('full-time')}" for i, (f, l, m) in enumerate(people, 1))
    yield "en", f"{K('id\tgiven_name\tfamily_name\twork_email\tcontract')}\n{body}"
    rows = "\n".join(f"\"{S(v.last())}, {S(v.first())}\",\"{S(v.address_en())}\",{S(v.phone_uk())},{K('monthly')}" for _ in range(2))
    yield "en", f"{K('customer,street,phone,billing_cycle')}\n{rows}"
    rows = "\n".join(f"{S(v.nir())};{S(v.last().upper())};{S(v.first())};{S(v.iban_fr())};{K('CDI')}" for _ in range(2))
    yield "fr", f"{K('nir;nom_usage;prenom;iban;type_contrat')}\n{rows}"
    rows = "\n".join(f"| {S(v.name())} | {S(v.phone_fr())} | {K('astreinte')} |" for _ in range(3))
    yield "fr", f"| {K('Qui')} | Téléphone | Rôle |\n|:---|:---:|---:|\n{rows}"
    rows = "\n".join(f"{K(site)},{S(v.login())},{S(v.password())}," for site in ("intranet", "wiki"))
    yield "en", f"{K('name,username,password,note')}\n{rows}"


def composite_dumps(v):
    first, last, mail = person(v)
    sql_last = v.last().replace("'", "''")
    yield "en", (f"{K('LOCK TABLES `contacts` WRITE;')}\nINSERT INTO `contacts` VALUES (17,'{S(v.first())}','{S(sql_last)}','{S(v.email())}',"
                 f"'{S(v.phone_fr_intl(''))}',NULL,1),(18,'{S(v.first())}','{S(slug(v.last()))}','{S(v.email())}',NULL,NULL,0);")
    yield "en", (f"{{\"_id\": {{\"$oid\": \"{K(v.hex(24))}\"}}, \"name\": {{\"first\": \"{S(first)}\", \"last\": "
                 f"\"{S(last)}\"}}, \"contacts\": [\"{S(mail)}\", \"{S(v.phone_uk())}\"]}}")
    yield "en", (f"HGETALL user:42\n1) \"email\"\n2) \"{S(v.email())}\"\n3) \"password_hash\"\n"
                 f"4) \"{S('$argon2id$v=19$m=65536,t=3,p=4$' + v.chars(22, B64) + '$' + v.chars(43, B64))}\"\n{K('5) "plan"')}")
    yield "en", (f"<order id=\"8841\"><buyer email=\"{S(v.email())}\"><fullName>{S(v.name())}</fullName></buyer>"
                 f"{K('<status>shipped</status>')}<card>{S(v.card())}</card></order>")
    yield "en", (f"{K('-[ RECORD 1 ]------')}\nfull_name  | {S(v.name())}\nbirth_date | {S(v.date('{y}-{m:02d}-{d:02d}'))}\n"
                 f"ssn        | {S(v.ssn_us())}\n{K('is_active  | t')}")


def composite_logs(v):
    request = K(v.uuid())
    yield "en", (f"{K('2026/03/02 11:02:14 [error]')} 31#31: *88 connect() failed, client: {S(v.ip())}, server: _, "
                 f"upstream: \"http://{S(v.ip_private())}:9000/\", {K('request: "GET /health HTTP/1.1"')}")
    yield "en", (f"Mar  2 11:02:14 {S(v.host())} sshd[2211]: Accepted publickey for {S(v.login())} from {S(v.ip())} "
                 f"{K('port 50122 ssh2: ED25519')}")
    yield "en", (f"{{\"level\":\"warn\",\"request_id\":\"{request}\",\"user_email\":\"{S(v.email())}\",\"remote_ip\":\"{S(v.ipv6())}\","
                 f"{K('"duration_ms":41')}}}")
    yield "en", (f"level=error msg=\"login rejected\" actor=\"{S(v.name())}\" src={S(v.ip_private())} "
                 f"{K('attempt=3 reason=locked')}")
    yield "en", (f"{K('postfix/smtp[991]: 4F2A11C0:')} to=<{S(v.email())}>, relay={S(v.host())}[{S(v.ip_private())}]:25, "
                 f"{K('delay=0.4, dsn=2.0.0, status=sent')}")


def composite_traces_and_diffs(v):
    yield "en", (f"{K("TypeError: Cannot read properties of undefined (reading 'id')")}\n"
                 f"    at charge (/Users/{S(v.login())}/code/shop/pay.js:88:14)\n    at {K('process.processTicksAndRejections')}\n"
                 f"  config: {{ apiKey: '{S(v.secret('stripe'))}', {K('timeout: 8000')} }}")
    yield "en", (f"{K('django.db.utils.OperationalError: connection refused')}\nsettings.DATABASES = "
                 f"{{'USER': 'app', 'PASSWORD': '{S(v.password())}', 'HOST': '{S(v.ip_private())}', {K("'PORT': 5432")}}}")
    yield "en", (f"{K('org.springframework.dao.DuplicateKeyException: Duplicate entry')} '{S(v.email())}' {K("for key 'uk_email'")}\n"
                 f"\t{K('... 42 common frames omitted')}")
    yield "en", (f"{K('@@ -12,7 +12,7 @@ services:')}\n     environment:\n-      SMTP_PASSWORD: {S(v.password())}\n"
                 f"+      SMTP_PASSWORD: ${{SMTP_PASSWORD}}\n{K('       SMTP_PORT: 587')}")
    yield "en", (f"From {K(v.hex(40))} Mon Sep 17 00:00:00 2001\nFrom: {S(v.name())} <{S(v.email())}>\n"
                 f"{K('Subject: [PATCH] retry on timeout')}\n\nSigned-off-by: {S(v.name())} <{S(v.email())}>")
    yield "en", f"{K('+++ b/terraform.tfvars')}\n+github_token = \"{S(v.secret('github_classic'))}\"\n{K('+replicas     = 2')}"


def composite_mail_threads(v):
    first, last, mail = person(v)
    yield "en", (f"On Tue, 3 Mar 2026 at 09:12, {S(f'{first} {last}')} <{S(mail)}> wrote:\n> {K('Please find the access details below.')}\n"
                 f"> user: audit\n> pass: {S(v.password())}\n>> {K('Could you resend them?')}")
    yield "fr", (f"De : {S(v.name())}\nEnvoyé : mardi 3 mars 2026 09:12\nÀ : {S(v.name())}\nObjet : {K('TR: accès extranet')}\n\n"
                 f"{K('Voici les codes :')} {S(v.login())} / {S(v.password())}")
    yield "en", (f"Received: from {S(v.host())} ([{S(v.ip_private())}]) by mx.example.com {K('with ESMTPS id 4Vq1')}\n"
                 f"Reply-To: {S(v.email())}\n{K('MIME-Version: 1.0')}")
    yield "fr", (f"{K('Le mar. 3 mars 2026 à 09:12,')} {S(v.name())} {K('a écrit :')}\n> {K("je suis en arrêt jusqu'à lundi,")}\n"
                 f"> {K('voyez avec')} {S(v.first())} au {S(v.phone_fr('.'))}")


# --- look-alikes that must survive -------------------------------------------------
def safe_hashes_and_ids(v):
    yield "en", K(f"Cherry-picked from {v.hex(40)} onto release/2.4, conflicts in src/parser.rs")
    yield "en", K(f"resolved \"https://registry.npmjs.org/ms/-/ms-2.1.3.tgz\"\n  integrity sha512-{v.chars(86, B64)}==")
    yield "en", K(f"name = \"serde\"\nversion = \"1.0.204\"\nchecksum = \"{v.hex(64)}\"")
    yield "en", K(f"golang.org/x/text v0.14.0 h1:{v.chars(43, B64)}=")
    yield "en", K(f"docker pull alpine:3.20\nDigest: sha256:{v.hex(64)}\nStatus: Image is up to date for alpine:3.20")
    yield "en", K(f"correlationId: {v.uuid()}, spanId: {v.hex(16)}, sampled: true")
    yield "en", K(f"down_revision = '{v.hex(12)}'\nrevision = '{v.hex(12)}'")
    yield "en", K(f"<script src=\"/assets/index-{v.chars(8)}.js\" integrity=\"sha384-{v.chars(64, B64)}\"></script>")


def safe_versions_and_numbers(v):
    yield "en", K("Assembly version 10.0.22631.4037, file version 6.2.9.1, build 20260114.3")
    yield "en", K("OpenSSL 3.0.13 30 Jan 2024 (Library: OpenSSL 3.0.13 30 Jan 2024)")
    yield "en", K("x = (-b + sqrt(b**2 - 4*a*c)) / (2*a), with a = 1.25, b = -3.5 and c = 0.75")
    yield "en", K("pi is close to 3.14159265358979 and e to 2.71828182845905")
    yield "en", K("epoch 1772445734 equals 2026-03-02T10:02:14+00:00")
    yield "fr", K("Le lot 4 contient 250 pièces de 12,5 mm, tolérance 0,05 mm, soit 3 125 mm au total.")
    yield "en", K("PASS 1482 tests, 0 failures, 12 skipped, 97.4% coverage in 48.21s")
    yield "en", K("rgba(34, 197, 94, 0.35) #0ea5e9 #111827cc hsl(217 91% 60%)")


def safe_code_auth(v):
    yield "en", K("export async function resetPassword(token: string, newPassword: string): Promise<void> {")
    yield "en", K("assert response.json() == {\"detail\": \"Invalid username or password\"}")
    yield "en", K("password = getpass.getpass(prompt=\"New password: \")")
    yield "en", K("secret := os.Getenv(\"SESSION_SECRET\")\nif secret == \"\" {\n\tlog.Fatal(\"SESSION_SECRET is not set\")\n}")
    yield "en", K("let token = tokenizer.next_token().ok_or(ParseError::UnexpectedEof)?;")
    yield "en", K("<input type=\"password\" name=\"password\" autocomplete=\"current-password\" required>")
    yield "en", K("api_key: Optional[str] = None\naccess_token: SecretStr\nrefresh_token_ttl: int = 3600")
    yield "en", K("errors.add(:password, :too_short, count: 12) if password.length < 12")
    yield "en", K("$password = Read-Host -AsSecureString -Prompt 'Password'")


def safe_references(v):
    yield "en", K("env:\n  DEPLOY_TOKEN: ${{ secrets.DEPLOY_TOKEN }}\n  NODE_ENV: production")
    yield "en", K("password = var.database_password\nsecret_key = data.vault_generic_secret.app.data[\"key\"]")
    yield "en", K("client-secret: ${OIDC_CLIENT_SECRET:?must be set}")
    yield "en", K("valueFrom:\n  secretKeyRef:\n    name: smtp\n    key: password")
    yield "en", K("password_file: /run/secrets/db_password\npassword_policy: strict")
    yield "en", K("MYSQL_ROOT_PASSWORD_FILE=/run/secrets/mysql_root")
    yield "en", K("API_KEY=<your-api-key>\nDB_PASSWORD=<set-me>\nJWT_SECRET=")
    yield "en", K("curl -H \"Authorization: Bearer $ACCESS_TOKEN\" https://api.example.com/v1/models")


def safe_docs(v):
    yield "en", K("OAuth 2.0 defines four grant types. The authorization code flow returns a short-lived code that the client "
                  "exchanges for an access token.")
    yield "en", K("The Authorization header carries the credentials. With the Basic scheme, the user name and the password are "
                  "joined by a colon and encoded in base64.")
    yield "en", K("### Parameters\n\n| Name | Type | Description |\n|---|---|---|\n| `api_key` | string | Key used to sign "
                   "requests |\n"
                  "| `timeout` | integer | Seconds before the call is aborted |")
    yield "fr", K("Le chiffrement au repos protège les données stockées sur le disque. La clé maîtresse reste dans un module "
                   "matériel.")
    yield "fr", K("Un jeton d'accès expire au bout d'une heure. Le client demande alors un nouveau jeton avec le jeton "
                   "d'actualisation.")
    yield "en", K("See RFC 6749 section 4.1, RFC 8446, ISO 8601, ISO/IEC 27001:2022, EN 301 549, IEEE 802.1Q and CVE-2021-44228.")
    yield "en", K("The IBAN has up to 34 alphanumeric characters: a country code, two check digits and the basic account number.")


def safe_prose(v):
    yield "fr", K("Une rose blanche fleurit près de la vieille pierre, au bord de la rivière.")
    yield "fr", K("Ma mère a acheté un costume bleu marine et des bougies à la violette.")
    yield "fr", K("Le berger garde ses moutons, le boucher ouvre à huit heures et le charpentier répare le toit.")
    yield "fr", K("Il est prudent et constant dans l'effort, c'est une belle victoire pour toute l'équipe.")
    yield "fr", K("Peux-tu me proposer un plan de migration en trois étapes, avec les risques de chacune ?")
    yield "fr", K("Bonjour, merci de résumer ce texte en cinq phrases simples, sans jargon.")
    yield "fr", K("Le jour où le disque a lâché, la sauvegarde de la veille a tout sauvé.")
    yield "en", K("Will the build pass if we mark the test as flaky and give it a grace period?")
    yield "en", K("The baker sold every loaf by noon, and the young stone mason had none left.")
    yield "en", K("She rose early, read the paper and hoped for a bit of good faith from the committee.")
    yield "en", K("Hope is not a strategy; write a runbook and test it every quarter.")
    yield "en", K("May I chase this bill in August, or should we wait until the summer sale is over?")
    yield "en", K("Explain the difference between a mutex and a semaphore with a short example.")
    yield "en", K("Please rewrite this paragraph in a friendlier tone and keep it under eighty words.")


def safe_infra(v):
    yield "en", K("upstream app { server app:8000 max_fails=3 fail_timeout=30s; keepalive 32; }")
    yield "en", K("FROM node:22-alpine AS build\nWORKDIR /srv\nCOPY package*.json ./\nRUN npm ci --omit=dev")
    yield "en", K("on:\n  push:\n    branches: [main]\njobs:\n  test:\n    runs-on: ubuntu-latest\n    steps:\n      - uses: "
                   "actions/checkout@v4")
    yield "en", K("CPU 12%, memory 418Mi/1Gi, load average: 0.42, 0.38, 0.31, listening on port 9090")
    yield "en", K("*/15 2-5 * * 1 /usr/local/bin/rotate-logs --keep 14 >> /var/log/rotate.log 2>&1")
    yield "en", K("readinessProbe:\n  httpGet:\n    path: /healthz\n    port: 8080\n  initialDelaySeconds: 5")
    yield "en", K("[Service]\nType=notify\nRestart=on-failure\nRestartSec=5s\nNoNewPrivileges=true")


def safe_css_sql_regex(v):
    yield "en", K(".card:hover > .title { transform: translateY(-2px); box-shadow: 0 4px 12px rgb(0 0 0 / 0.15); }")
    yield "en", K("@font-face { font-family: \"Inter\"; src: url(\"/fonts/inter-v13-latin-600.woff2\") format(\"woff2\"); }")
    yield "en", K("CREATE TABLE accounts (\n  id bigserial PRIMARY KEY,\n  full_name text NOT NULL,\n  phone varchar(20),\n  "
                   "password_hash char(60)\n);")
    yield "en", K("CREATE INDEX CONCURRENTLY idx_sessions_token ON sessions (token) WHERE revoked_at IS NULL;")
    yield "en", K("Index Scan using users_pkey on users  (cost=0.42..8.44 rows=1 width=96) (actual time=0.021..0.022 rows=1 "
                   "loops=1)")
    yield "en", K(r"EMAIL_RE = re.compile(r'[\w.+-]+@[\w-]+\.[\w.-]+')")
    yield "en", K(r"^(?:\+33|0)[1-9](?:[ .-]?\d{2}){4}$ matches a French phone number")
    yield "en", K(r"grep -rnE '(password|secret|token)\s*[:=]' --include='*.yml' .")
    yield "en", K(r"const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[1-5][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i;")


def safe_logs(v):
    yield "en", K("2026-03-02 10:02:14.512 UTC [71] LOG:  checkpoint complete: wrote 412 buffers (2.5%); sync=0.004 s")
    yield "en", K("WARN  [main] o.s.b.a.orm.jpa.JpaBaseConfiguration : spring.jpa.open-in-view is enabled by default")
    yield "en", K(f"INFO worker=3 job={v.uuid()} state=done attempts=1 elapsed=412ms")
    yield "en", K("error[E0502]: cannot borrow `items` as mutable because it is also borrowed as immutable\n  --> "
                   "src/main.rs:14:5")
    yield "en", K("npm WARN deprecated inflight@1.0.6: This module is not supported, and leaks memory.")
    yield "fr", K("ERREUR : échec de l'authentification, mot de passe incorrect (tentative 2 sur 5)")


def safe_changelog_and_products(v):
    yield "en", K("## 4.2.0 (2026-03-02)\n\n### Added\n- Password strength meter\n- Token refresh without reload\n\n### Fixed\n"
                   "- Crash on empty input (#1482)")
    yield "en", K(f"* {v.hex(7)} feat(auth): rotate session token after login\n* {v.hex(7)} chore(deps): bump vite from 5.4.2 to 5.4.8")
    yield "en", K("BREAKING CHANGE: the `secret` option is now required and must be at least 32 bytes long.")
    yield "fr", K("- Correction : le champ mot de passe n'est plus vidé après une erreur\n- Ajout : export CSV des tableaux")
    yield "en", K("Compare Redis, Valkey and Memcached for session storage, then pick one for a small React app.")
    yield "en", K("Grafana, Loki and Prometheus run in the monitoring namespace; Traefik handles TLS.")
    yield "fr", K("Faut-il choisir Terraform ou Ansible pour provisionner des machines virtuelles Debian ?")
    yield "en", K("The Raspberry Pi 5 boots from NVMe, while the ESP32-S3 uses SPI flash.")


CATEGORIES = [
    secrets_containers, secrets_iac, secrets_ci_logs, secrets_dotfiles, secrets_app_config, secrets_shell_and_sql,
    secrets_network_gear, secrets_protocols, secrets_prose_fr, secrets_prose_en, secrets_awkward, secrets_wrapped,
    encoding_transport, encoding_markup, encoding_unicode, identity_prose_fr, identity_prose_en,
    identity_case_files, identity_records, identity_paths_and_logins, identity_birth_dates, identity_addresses,
    identity_phones, identity_documents, identity_financial, composite_tables, composite_dumps, composite_logs,
    composite_traces_and_diffs, composite_mail_threads, safe_hashes_and_ids, safe_versions_and_numbers,
    safe_code_auth, safe_references, safe_docs, safe_prose, safe_infra, safe_css_sql_regex, safe_logs,
    safe_changelog_and_products,
]
