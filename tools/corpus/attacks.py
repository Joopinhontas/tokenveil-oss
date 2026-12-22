"""Attacks split: formats written blind, without looking at the engine.

Same contract as tune.py: each function yields (lang, annotated text) pairs.
The templates hunt for what tune.py does not cover: work material pasted as it
is, weak or unlabelled secrets, names of many origins, sloppy formats, and
harmless look-alikes that must survive.
"""
import base64
import html
import json
import quopri
import string
import unicodedata
import urllib.parse

from tools.corpus.model import K, S
from tools.corpus.values import B64, HEX, LOWER, URLSAFE, b64, grouped, luhn_digit

quote = urllib.parse.quote
UPPER_DIGITS = string.ascii_uppercase + string.digits
BACKSLASH = chr(92)

POOLS = {
    "first": ["Joséphine", "Thibault", "Zinedine", "Solveig", "Xiaoming", "Nguyet", "Chukwuemeka", "Yevgeniya", "Aurélien",
              "Francesca", "Ignacio", "Wilhelmina", "Gunnar", "Saoirse", "Abdoulaye", "Ines-Maria", "Krzysztof", "Parisa",
              "Hiroshi", "Moustapha", "Bérengère", "Lakshmi", "Dimitrios", "Zsófia", "Leocadia", "Torbjørn", "Guillemette",
              "Rajesh", "Mireille", "Anselme"],
    "last": ["Grandjean", "Oyelaran", "Szczepański", "Bjørnstad", "D'Angelo", "Ben Youssef", "de La Rochette", "Sørensen",
             "El Khoury", "García Márquez", "Van der Meer", "von Reichenbach", "Çelikkol", "Venkataraman", "Kowalczyk",
             "Mac Giolla", "Saint-Hilaire", "Petrosyan", "Nakashima", "Håkansson", "Rousselot", "Quintanilla", "Adebayo",
             "Brennecke", "Di Lorenzo", "Thorvaldsen", "Laframboise", "Bouazizi", "Hosseinzadeh", "Winterbottom"],
    "words": ["nordhavn", "calypso", "tramontane", "obsidian", "meridien", "valmont", "kestrel", "saphir"],
}

# Ordinary words people really use as passwords: the value looks like prose.
WEAK_WORDS = ["Soleil", "Printemps", "Chocolat", "Bretagne", "Dragon", "Monkey", "Sunshine", "Liverpool", "Papillon", "Azerty"]
PHRASE_WORDS = ["cheval", "violet", "marteau", "orage", "tulipe", "wagon", "pickle", "saddle", "harbor", "lantern", "muffin", "glacier"]


# --- helpers ---------------------------------------------------------------------
def weak(v):
    return v.pick(WEAK_WORDS) + v.pick(["", "!", "?", "*"]) + str(v.int(10, 2026)) + v.pick(["", "!", "$"])


def phrase(v, sep=" "):
    start = v.int(0, len(PHRASE_WORDS) - 1)
    return sep.join(PHRASE_WORDS[(start + i * 5) % len(PHRASE_WORDS)] for i in range(4))


def ascii_slug(text):
    plain = unicodedata.normalize("NFKD", text.replace("ø", "o").replace("Ø", "O")).encode("ascii", "ignore").decode()
    return "".join(c for c in plain.lower() if c.isalnum())


def mail_of(v, first, last, tld="fr"):
    return f"{ascii_slug(first)}.{ascii_slug(last)}@{v.word()}-{v.chars(3, LOWER)}.{tld}"


def login_of(first, last):
    return ascii_slug(first)[0] + ascii_slug(last)


def person(v):
    """first name, last name, e-mail and login that belong together."""
    first, last = v.first(), v.last()
    return first, last, mail_of(v, first, last), login_of(first, last)


def iban(v, country, letters=""):
    sizes = {"ES": 20, "NL": 10, "BE": 12, "PT": 21, "LU": 16}
    bban = letters + v.digits(sizes[country])
    as_digits = "".join(str(int(c, 36)) for c in bban + country + "00")
    return f"{country}{98 - int(as_digits) % 97:02d}{bban}"


def bsn_nl(v):
    """Dutch citizen number, valid for the 11-test."""
    while True:
        body = str(v.int(10000000, 99999999))
        check = sum(int(c) * w for c, w in zip(body, range(9, 1, -1))) % 11
        if check < 10:
            return f"{body}{check}"


def personnummer_se(v):
    body = f"{v.int(50, 99)}{v.int(1, 12):02d}{v.int(1, 28):02d}{v.digits(3)}"
    return f"{body[:6]}-{body[6:]}{luhn_digit(body)}"


def hetu_fi(v):
    day, seq = f"{v.int(1, 28):02d}{v.int(1, 12):02d}{v.int(50, 99)}", v.digits(3)
    return f"{day}-{seq}{'0123456789ABCDEFHJKLMNPRSTUVWXY'[int(day + seq) % 31]}"


def nie_es(v):
    number = v.int(1000000, 9999999)
    return f"X{number}{'TRWAGMYFPDXBNJZSQVHLCKE'[number % 23]}"


def pesel_pl(v):
    body = f"{v.int(50, 99)}{v.int(1, 12):02d}{v.int(1, 28):02d}{v.digits(4)}"
    return body + str(-sum(int(c) * w for c, w in zip(body, (1, 3, 7, 9) * 3)) % 10)


def sin_ca(v):
    body = v.pick("12456") + v.digits(7)
    return grouped(body + luhn_digit(body), 3)


def unicode_escaped(text):
    return "".join(f"{BACKSLASH}u{ord(c):04x}" for c in text)


# --- secrets ---------------------------------------------------------------------
def unfamiliar_tokens(v):
    """Providers tune.py does not list, and formats nobody has a rule for."""
    yield "en", f"{K('Fly deploy token:')} {S('Fm' + 'B2_' + v.chars(90, URLSAFE))}"
    yield "en", f"CLOUDFLARE_API_TOKEN={S(v.chars(40, URLSAFE))}\n{K('CLOUDFLARE_ZONE=production')}"
    yield "en", f"{K('age identity')}\n{S('AGE-SECRET' + '-KEY-1' + v.chars(58, 'QPZRY9X8GF2TVDW0S3JN54KHCE6MUA7L'))}"
    yield "en", f"mapbox {S('sk' + '.eyJ1' + v.chars(60) + '.' + v.chars(22))} {K('for the map tiles')}"
    yield "en", f"{K('discord bot')} {S('MT' + v.chars(24) + '.G' + v.chars(5) + '.' + v.chars(38, URLSAFE))}"
    yield "en", f"azure client secret {S(v.chars(3) + '8Q~' + v.chars(34, URLSAFE))} {K('expires in 6 months')}"
    yield "en", f"{K('twilio')} sid {S('AC' + v.hex(32))} auth {S(v.hex(32))}"
    yield "fr", f"la clé de licence du scanner : {S('-'.join(v.chars(5, UPPER_DIGITS) for _ in range(5)))}, {K('valable deux ans')}"
    yield "fr", f"jeton interne {S(v.word().upper() + '_' + v.chars(8, UPPER_DIGITS) + '.' + v.hex(24))} {K('à renouveler chaque trimestre')}"
    yield "en", f"{K('Our gateway signs requests with')} hmac key {S(v.hex(64))}"
    yield "en", f"{K('TOTP seed for the shared account:')} {S(grouped(v.chars(32, string.ascii_uppercase + '234567')).lower())}"
    yield "en", f"otpauth://totp/Intranet:ops?secret={S(v.chars(32, string.ascii_uppercase + '234567'))}&{K('digits=6&period=30')}"
    yield "en", f"{K('2FA backup codes:')}\n" + "\n".join(S(f"{v.digits(4)}-{v.digits(4)}") for _ in range(4))
    yield "en", f"[Interface]\nPrivateKey = {S(v.chars(43, B64) + '=')}\n{K('ListenPort = 51820')}\n\n[Peer]\nPresharedKey = {S(v.chars(43, B64) + '=')}"
    yield "en", f"{K('presigned')} https://files.example.net/report.pdf?{K('X-Amz-Expires=3600')}&X-Amz-Signature={S(v.hex(64))}"
    yield "en", f"https://demo.blob.core.windows.net/exports/a.csv?{K('sv=2023-11-03&sp=r')}&sig={S(quote(v.chars(43, B64) + '=', safe=''))}"


def env_layouts(v):
    yield "en", f"# old: SMTP_PASS={S(v.password())}\nSMTP_PASS={S(v.password())}\n{K('SMTP_PORT=587')}"
    yield "fr", f"{K('# fichier .env de recette')}\nBDD_MDP={S(weak(v))}\n{K('BDD_HOTE=localhost')}\n{K('DELAI_SESSION=3600')}"
    yield "en", f"ADMIN_USER={S(v.login())}\nADMIN_PW=\"{S(v.password() + ' ' + v.password())}\"\n{K('ADMIN_PANEL_ENABLED=true')}"
    yield "en", f"SIGNING_SALT={S(v.hex(32))}\n{K('GIT_COMMIT=' + v.hex(40))}\n{K('BUILD_NUMBER=4127')}"
    yield "en", f"{K('NEXT_PUBLIC_SITE_NAME=Catalogue')}\nNEXTAUTH_SECRET={S(b64(v.chars(32)))}\n{K('NODE_ENV=test')}"
    yield "en", f"$env:SQL_PASSWORD = \"{S(v.password())}\"\n{K('$env:ASPNETCORE_ENVIRONMENT = \"Development\"')}"
    yield "en", f"setx BACKUP_KEY {S(v.token(20))} /M\n{K('setx EDITOR notepad')}"
    yield "en", f"export KUBE_TOKEN=$(echo {S(b64(v.token(30)))} | base64 -d)"
    yield "en", f"PASS_1={S(v.password())}\nPASS_2={S(weak(v))}\n{K('PASS_COUNT=2')}"
    yield "en", f"{K('FEATURE_PASSWORD_RESET=enabled')}\n{K('TOKEN_TTL=900')}\n{K('SECRET_ROTATION_DAYS=90')}\nMASTER_KEY={S(v.hex(32))}"


def yaml_layouts(v):
    yield "en", (f"{K('apiVersion: v1')}\nkind: Secret\nmetadata:\n  {K('name: billing-db')}\nstringData:\n  username: billing\n"
                 f"  password: {S(v.password())}\n---\n{K('apiVersion: apps/v1')}\n{K('kind: Deployment')}")
    yield "en", (f"x-db: &db\n  {K('POSTGRES_DB: shop')}\n  POSTGRES_PASSWORD: {S(weak(v))}\nservices:\n  api:\n    environment:\n"
                 f"      {K('<<: *db')}\n      STRIPE_KEY: {S(v.secret('stripe'))}")
    yield "en", f"environment:\n  - {K('TZ=Europe/Paris')}\n  - {K('PUID=1000')}\n  - MYSQL_ROOT_PASSWORD={S(v.password_plain())}"
    yield "en", (f"- hosts: web\n  vars:\n    ansible_become_pass: {S(v.password())}\n    {K('ansible_python_interpreter: /usr/bin/python3')}\n"
                 f"  tasks:\n    - {K('name: install nginx')}")
    yield "en", f"users:\n- name: {S(v.login())}\n  user:\n    token: {S(v.jwt())}\n{K('current-context: staging')}"
    yield "en", (f"credentials:\n  - id: 1\n    user: backup\n    secret: >-\n      {S(v.token(30))}\n      {S(v.token(30))}\n"
                 f"  - id: 2\n    {K('secret: ${VAULT_SECRET}')}")
    yield "fr", f"annuaire:\n  compte: {S(v.login())}\n  motdepasse: '{S(weak(v))}'   {K('# à changer après la recette')}\n  {K('port: 636')}"
    yield "en", f"{{host: localhost, user: app, pass: {S(v.password_plain())}, {K('port: 3306')}}}"
    yield "en", (f"deploy:\n  stage: deploy\n  variables:\n    {K('GIT_DEPTH: 10')}\n    SSH_KEY_PASSPHRASE: \"{S(phrase(v))}\"\n"
                 f"  script:\n    - {K('./deploy.sh --env staging')}")
    yield "en", f"basicAuth:\n  users:\n    - \"ops:{S('$apr1$' + v.chars(8) + '$' + v.chars(22))}\"\n{K('entryPoints: [websecure]')}"
    yield "en", f"{K('replicas: 2')}\n? db_pwd\n: {S(v.password_plain())}\n{K('restartPolicy: Always')}"


def json_layouts(v):
    first, last, mail, login = person(v)
    inner = json.dumps({"user": "@U", "password": "@P"}).replace("@U", S(login)).replace("@P", S(v.password()))
    yield "en", '{"level":"error","msg":' + json.dumps("body was @@").replace("@@", inner.replace('"', BACKSLASH + '"')) + "}"
    yield "en", (f'{{"ts":1718812345,"evt":"login","email":"{S(mail)}"}}\n{{"ts":1718812399,{K(chr(34) + "evt" + chr(34) + ":" + chr(34) + "heartbeat" + chr(34))}}}\n'
                 f'{{"ts":1718812401,"evt":"reset","newPassword":"{S(weak(v))}"}}')
    yield "en", (f'{{"auths":{{"registry.example.com":{{"auth":"{S(b64("ci:" + v.token(20)))}"}}}},'
                 f'{K(chr(34) + "credsStore" + chr(34) + ":" + chr(34) + "desktop" + chr(34))}}}')
    yield "en", (f'{{"person":{{"name":{{"given":"{S(first)}","family":"{S(last)}"}},"contacts":[{{"type":"mobile","value":"{S(v.phone_fr(""))}"}}]}},'
                 f'{K(chr(34) + "locale" + chr(34) + ":" + chr(34) + "fr-FR" + chr(34))}}}')
    yield "en", (f'{{"resources":[{{"type":"aws_db_instance","instances":[{{"attributes":{{"username":"master","password":"{S(v.password())}",'
                 f'{K(chr(34) + "engine_version" + chr(34) + ":" + chr(34) + "15.4" + chr(34))}}}}}]}}]}}')
    yield "en", (f'{{"credentials":[["ftp","{S(v.password_plain())}"]],{K(chr(34) + "retries" + chr(34) + ":3")}}}')
    yield "en", (f'{{"id":"{K(v.uuid())}","key":"db.password","value":"{S(v.password())}"}}')
    yield "en", (f'{{"key":"log.level","value":"{K("verbose")}"}},{{"key":"smtp.secret","value":"{S(v.token(18))}"}}')
    yield "es", (f'{{"nombre":"{S(first)}","apellidos":"{S(last)}","contraseña":"{S(weak(v))}",'
                 f'{K(chr(34) + "activo" + chr(34) + ":true")}}}')
    yield "de", (f'{{"vorname":"{S(first)}","nachname":"{S(last)}","passwort":"{S(v.password_plain())}",'
                 f'{K(chr(34) + "sprache" + chr(34) + ":" + chr(34) + "de" + chr(34))}}}')
    yield "en", (f'{{"type":"service_account",{K(chr(34) + "project_id" + chr(34) + ":" + chr(34) + "demo-project" + chr(34))},'
                 f'"private_key_id":"{S(v.hex(40))}"}}')


def infra_files(v):
    yield "en", f"provider \"postgresql\" {{\n  username = \"admin\"\n  password = \"{S(v.password())}\"\n  {K('sslmode  = \"require\"')}\n}}"
    yield "en", (f"variable \"db_password\" {{\n  {K('type        = string')}\n  {K('description = \"Password of the main database\"')}\n"
                 f"  default     = \"{S(weak(v))}\"\n  {K('sensitive   = true')}\n}}")
    yield "en", f"db_creds = {{\n  {K('engine = \"mysql\"')}\n  pwd    = \"{S(v.password_plain())}\"\n}}\n{K('region = \"eu-west-1\"')}"
    yield "en", f"FROM python:3.12-slim\nARG PIP_INDEX_URL=https://ci:{S(v.token(24))}@pypi.example.com/simple\n{K('RUN pip install -r requirements.txt')}"
    yield "en", f"{K('FROM node:20-alpine')}\nRUN npm config set //registry.npmjs.org/:_authToken {S(v.secret('npm'))}\n{K('EXPOSE 3000')}"
    yield "en", f"<server>\n  <id>nexus</id>\n  <username>{S(v.login())}</username>\n  <password>{S('{' + v.chars(43, B64) + '=}')}</password>\n</server>"
    yield "en", f"<Connection host=\"localhost\" {K('timeout=\"30\"')} login=\"sa\" pwd=\"{S(v.password_plain())}\"/>"
    yield "en", f"<secret><![CDATA[{S(v.password() + '&' + v.password())}]]></secret>\n{K('<retry max=\"3\"/>')}"
    yield "en", f"{K('# GitHub Actions')}\n      - run: ./publish.sh\n        env:\n          NUGET_KEY: {S('oy2' + v.chars(43, LOWER + '234567'))}\n          {K('DOTNET_NOLOGO: true')}"
    yield "en", f"pipeline {{\n  environment {{ SONAR_TOKEN = '{S('sq' + 'p_' + v.hex(40))}' }}\n  {K('stages { stage(\"Build\") { steps { sh \"make\" } } }')}\n}}"
    yield "en", f"[credentials]\nkeyring: {S(v.password_plain())}\n\n[global]\n{K('timeout = 60')}\n{K('index-url = https://pypi.org/simple')}"
    yield "en", f"ldap.bind.dn=cn=svc,dc=example\nldap.bind.credentials={S(v.password())}\n{K('ldap.bind.timeout.ms=2500')}"
    yield "en", f"machine git.example.com\nlogin {S(v.login())}\npassword {S(v.token(26))}\n{K('protocol https')}"
    yield "en", f"localhost:5432:{K('*')}:app:{S(v.password_plain())}"
    yield "en", f"network={{\n  ssid=\"Atelier\"\n  psk=\"{S(phrase(v, '-'))}\"\n  {K('key_mgmt=WPA-PSK')}\n}}"


def shell_sessions(v):
    yield "en", f"$ echo '{S(v.password())}' | sudo -S {K('apt-get update')}"
    yield "en", f"PGPASSWORD='{S(v.password())}' psql -h localhost -U app {K('-c \"select count(*) from orders\"')}"
    yield "en", f"net use Z: {BACKSLASH * 2}nas{BACKSLASH}share /user:{S(v.login())} {S(v.password())} {K('/persistent:yes')}"
    yield "en", f"smbclient //nas/share -U '{S(v.login())}%{S(v.password_plain())}' {K('-c ls')}"
    yield "en", f"{K('az login --service-principal')} -u {v.uuid()} -p {S(v.chars(34, URLSAFE))} {K('--tenant example.com')}"
    yield "en", f"kubectl create secret generic db {K('--from-literal=user=app')} --from-literal=password={S(v.password())}"
    yield "en", f"htpasswd -bc .htpasswd {S(v.login())} {S(weak(v))}"
    yield "en", f"curl -s -X POST {K('https://api.example.com/login')} -d 'username=ops&password={S(quote(v.password(), safe=''))}'"
    yield "en", f"curl {K('-H \"Content-Type: application/json\"')} -d '{{\"pin\":\"{S(v.digits(6))}\",\"user\":\"{S(v.login())}\"}}' {K('http://localhost:8080/auth')}"
    yield "en", f"helm upgrade api ./chart --set image.tag={K('v2.14.0')} --set auth.rootPassword={S(v.token(16))} {K('--wait --timeout 5m')}"
    yield "en", f"{K('Enter host password for user')} 'ops':\n{S(v.password())}\n{K('HTTP/1.1 200 OK')}"
    yield "en", f"7z x archive.7z -p{S(weak(v))} {K('-o/tmp/out')}\nunzip -P {S(v.password_plain())} {K('data.zip')}"
    yield "en", f"wget --user={S(v.login())} --password='{S(v.password())}' {K('https://example.org/dump.tar.gz')}"
    yield "en", f"  501  {K('cd /var/www')}\n  502  export GH_TOKEN={S(v.secret('github_classic'))}\n  503  {K('git status')}"
    yield "en", f"New-LocalUser \"{S(v.login())}\" -Password (ConvertTo-SecureString \"{S(v.password())}\" {K('-AsPlainText -Force')})"
    yield "en", f"echo {S(v.login())}:{S(v.password_plain())} | chpasswd && {K('systemctl reload sshd')}"


def dsn_variants(v):
    yield "en", f"mysql+pymysql://{S(v.login())}:{S(quote(v.password(), safe=''))}@localhost/shop?{K('charset=utf8mb4')}"
    yield "en", f"host=localhost {K('port=5432')} dbname=crm user={S(v.login())} password={S(v.password_plain())} {K('connect_timeout=10')}"
    yield "en", f"sftp://{S(v.login())}:{S(v.password())}@files.example.com:22/{K('incoming/invoices')}"
    yield "en", f"{K('Driver={ODBC Driver 18 for SQL Server}')};Server=localhost;Uid=report;Pwd={S(v.password())};"
    yield "en", f"ldaps://cn=reader,dc=example:{S(v.password_plain())}@localhost:636"
    yield "en", f"smtp://{S(quote(v.email(), safe=''))}:{S(v.token(16))}@smtp.example.com:587"
    yield "en", f"oracle: {S(v.login())}/{S(v.password_plain())}@//localhost:1521/{K('ORCLPDB1')}"
    yield "en", f"Endpoint=sb://demo.example.net/;SharedAccessKeyName=root;SharedAccessKey={S(v.chars(43, B64) + '=')}"
    yield "en", f"git remote add origin https://oauth2:{S(v.secret('gitlab'))}@gitlab.example.com/{K('tools/site.git')}"
    yield "en", f"rtsp://viewer:{S(weak(v))}@{S(v.ip_private())}:554/{K('stream1')}"
    yield "en", f"{K('DATABASE_URL=postgres://user:password@localhost:5432/dbname')}  {K('# example from the docs')}"


def http_captures(v):
    yield "en", (f"POST /oauth/token HTTP/1.1\n{K('Host: auth.example.com')}\n{K('Content-Type: application/x-www-form-urlencoded')}\n\n"
                 f"grant_type=password&username={S(v.login())}&password={S(quote(v.password(), safe=''))}")
    yield "en", (f'{{"log":{{"entries":[{{"request":{{"method":"GET","headers":[{{"name":"Authorization","value":"Bearer {S(v.token(44))}"}},'
                 f'{{"name":"Accept","value":"{K("text/html")}"}}]}}}}]}}}}')
    yield "en", f"< HTTP/2 200\n< {K('cache-control: max-age=600')}\n< set-cookie: remember_me={S(quote(b64(v.email() + ':' + v.hex(16)), safe=''))}; {K('SameSite=Lax')}"
    yield "en", f"{K('X-Request-Id: ' + v.uuid())}\nX-Forwarded-For: {S(v.ip())}, {S(v.ip())}\nX-Auth-User: {S(v.email())}"
    yield "en", f"{K('Authorization: Digest')} username=\"{S(v.login())}\", {K('realm=\"intranet\"')}, response=\"{S(v.hex(32))}\""
    yield "en", f"fetch({K(chr(34) + '/api/orders' + chr(34))}, {{headers: {{\"x-session\": \"{S(v.token(32))}\", {K(chr(34) + 'accept-language' + chr(34) + ': ' + chr(34) + 'fr' + chr(34))}}}}})"
    yield "en", f"https://app.example.com/reset-password?uid=812&token={S(v.hex(48))}&{K('lang=fr')}"
    yield "en", f"https://app.example.com/callback#id_token={S(v.jwt())}&{K('token_type=Bearer&expires_in=3600')}"
    yield "en", f"_ga=GA1.2.{v.digits(9)}; PHPSESSID={S(v.chars(26, LOWER + string.digits))}; {K('theme=dark')}"
    yield "en", f"{K('--boundary42')}\n{K('Content-Disposition: form-data; name=\"password\"')}\n\n{S(v.password())}\n--boundary42--"
    yield "en", f"{K('HTTP/1.1 401 Unauthorized')}\n{K('WWW-Authenticate: Bearer realm=\"api\", error=\"invalid_token\"')}"


def source_code(v):
    first, last, mail, login = person(v)
    yield "en", f"{K('func TestLogin(t *testing.T) {')}\n\tgot := Login(\"{S(login)}\", \"{S(v.password())}\")\n\t{K('if got != nil { t.Fatal(got) }')}\n}}"
    yield "en", f"def connect({K('host=\"localhost\"')}, user=\"app\", pwd=\"{S(v.password_plain())}\"):\n    {K('return Pool(host, user, pwd)')}"
    yield "en", f"{K('var options = new DbOptions();')}\noptions.Credential = new NetworkCredential(\"{S(login)}\", \"{S(v.password())}\");"
    yield "en", f"let key: &str = \"{S(v.token(32))}\"; {K('// AES-256 key, 32 bytes')}"
    yield "en", f"$db = new PDO('mysql:host=localhost;dbname=shop', 'root', '{S(v.password())}');\n{K('$db->setAttribute(PDO::ATTR_ERRMODE, PDO::ERRMODE_EXCEPTION);')}"
    yield "en", f"{K('class SessionStore')}\n  SECRET = '{S(v.hex(64))}'.freeze\n  {K('MAX_AGE = 3600')}\nend"
    yield "en", f"val conn = DriverManager.getConnection(url, \"app\", \"{S(v.password())}\") {K('// TODO use a pool')}"
    yield "en", f"/* temp: login as {S(login)} / {S(weak(v))} until SSO works */\n{K('export function loginWithSso(redirectUri) {')}"
    yield "en", f"#define WIFI_PASS \"{S(phrase(v))}\"\n{K('#define WIFI_RETRY_MAX 5')}"
    yield "en", f"{K('describe(\"signup form\", () => {')}\n  fill('#email', '{S(mail)}');\n  fill('#name', '{S(first)} {S(last)}');\n{K('  click(\"#submit\");')}"
    yield "en", f"private static final String K = \"{S(v.chars(32))}\";\n{K('private static final int BUFFER_SIZE = 8192;')}"
    yield "en", f"my $ftp_pw = q{{{S(v.password())}}};\n{K('use strict; use warnings;')}"
    yield "en", f"headers = {{\"Authorization\": \"Bearer \" + \"{S(v.token(40))}\"}}\n{K('response = requests.get(url, headers=headers, timeout=30)')}"
    yield "en", f"secret_parts = [\"{S(v.token(14))}\", \"{S(v.token(14))}\"]\n{K('secret = \"\".join(secret_parts)')}"
    yield "en", f"assert decrypt(blob, passphrase=\"{S(phrase(v))}\") == {K('b\"hello world\"')}"
    yield "en", f"Dim pwd As String: pwd = \"{S(v.password_plain())}\"\n{K('Range(\"A1\").Select')}"
    yield "en", f"  .env(\"APP_KEY\", \"base64:{S(v.chars(43, B64) + '=')}\")\n  {K('.env(\"APP_DEBUG\", \"false\")')}"
    yield "fr", f"{K('# contournement pour le client')} {S(first)} {S(last)}{K(', voir ticket 4821')}\n{K('if montant_total > plafond: raise PlafondDepasse()')}"


def network_gear(v):
    yield "en", (f"{K('version 15.2')}\n{K('hostname sw-floor2-01')}\nenable secret 5 {S('$1$' + v.chars(4) + '$' + v.chars(22))}\n"
                 f"username {S(v.login())} privilege 15 password 7 {S(v.chars(18, '0123456789ABCDEF'))}\n{K('spanning-tree mode rapid-pvst')}")
    yield "en", f"snmp-server community {S(v.word() + v.digits(4))} RO\n{K('snmp-server enable traps')}"
    yield "en", f"interface Vlan20\n {K('description users floor 2')}\n ip address {S(v.ip_private())} {K('255.255.255.0')}\n {K('no shutdown')}"
    yield "en", f"crypto isakmp key {S(v.token(22))} address {S(v.ip())}\n{K('crypto isakmp policy 10')}"
    yield "en", f"config user local\n    edit \"{S(v.login())}\"\n        set passwd ENC {S(b64(v.chars(48)))}\n        {K('set type password')}\n    next\nend"
    yield "en", f"tacacs-server host {S(v.ip_private())} key {S(v.password())}\n{K('aaa new-model')}"
    yield "en", f"/ppp secret add name={S(v.login())} password={S(v.password_plain())} {K('service=l2tp profile=default')}"
    yield "en", f"set system login user {S(v.login())} authentication encrypted-password \"{S('$5$' + v.chars(8) + '$' + v.chars(43))}\""
    yield "en", f"neighbor {S(v.ip())} {K('remote-as 65010')}\nneighbor {S(v.ip())} password {S(v.password())}"
    yield "en", f"{S(v.ip_private())}    {S(v.mac())}    {K('dynamic')}\n{S(v.ip_private())}    {S(v.mac('-'))}    {K('static')}"
    yield "en", f"option host-name \"laptop-{S(v.login())}\";\nhardware ethernet {S(v.mac())};\nfixed-address {S(v.ip_private())};\n{K('default-lease-time 600;')}"
    yield "en", f"inet6 {S('fe80::' + ':'.join(v.hex(4) for _ in range(4)))}/64 {K('scope link')}\ninet {S(v.ip_private())}/24 {K('scope global eth0')}"
    yield "en", f"{K('permit ip any any')}\n{K('deny tcp any any eq 23')}\n{K('access-list 101 permit udp any any eq 53')}"


def sql_results(v):
    people = [person(v) for _ in range(3)]
    rows = "\n".join(f" {i + 1} | {S(f + ' ' + l)} | {S(m)} | {K('t')}" for i, (f, l, m, _) in enumerate(people))
    yield "en", f"{K(' id | full_name | email | active ')}\n----+-----------+-------+--------\n{rows}\n{K('(3 rows)')}"
    body = "\n".join(f"| {S(g)} | {S(v.password_plain())} | {K('2024-03-11 09:00:00')} |" for *_, g in people)
    yield "en", f"+-------+----------+---------------------+\n| {K('login')} | pwd      | {K('created_at')} |\n+-------+----------+---------------------+\n{body}\n{K('3 rows in set (0.01 sec)')}"
    first, last, mail, login = people[0]
    record = f"-[ RECORD 1 ]{'-' * 12}\nnom       | {S(last)}\nprenom    | {S(first)}\ntelephone | {S(v.phone_fr())}\n{K('solde     | 120.50')}"
    yield "fr", record
    yield "en", f"UPDATE accounts SET password = '{S(v.password())}', {K('updated_at = now()')} WHERE email = '{S(mail)}';"
    yield "en", f"ALTER LOGIN [{S(login)}] WITH PASSWORD = N'{S(v.password())}' {K('MUST_CHANGE, CHECK_EXPIRATION = ON')};"
    yield "en", f"INSERT INTO t_contact VALUES (17,'{S(last.replace(chr(39), chr(39) * 2))}','{S(first)}','{S(v.phone_fr_intl(''))}',{K('NULL,0')});"
    yield "en", f"SELECT * FROM patients WHERE ssn = '{S(v.ssn_us())}' {K('ORDER BY admitted_at DESC LIMIT 10')};"
    yield "en", f"GRANT ALL ON shop.* TO '{S(login)}'@'%' IDENTIFIED BY PASSWORD '{S('*' + v.hex(40).upper())}';"
    yield "en", f"{K('ERROR:  duplicate key value violates unique constraint \"users_email_key\"')}\nDETAIL:  Key (email)=({S(mail)}) already exists."
    yield "en", f"db.users.insertOne({{ name: \"{S(first)} {S(last)}\", pin: \"{S(v.digits(6))}\", {K('role: \"viewer\"')} }})"
    yield "en", f"127.0.0.1:6379> GET session:{S(v.token(24))}\n{K('(nil)')}\n127.0.0.1:6379> AUTH {S(v.token(20))}\n{K('OK')}"
    yield "en", K("CREATE TABLE users (id serial PRIMARY KEY, first_name text NOT NULL, password_hash char(60), phone varchar(20));")


def delimited_tables(v):
    people = [person(v) for _ in range(3)]
    yield "fr", (f"{K('Nom	Prénom	Service	Poste')}\n"
                 + "\n".join(f"{S(l.upper())}\t{S(f)}\t{K(d)}\t{v.digits(4)}" for (f, l, *_), d in zip(people, ["Achats", "Logistique", "Qualité"])))
    yield "en", "\n".join(f"{S(l)}, {S(f)}; {S(v.phone_uk())}; {K('Sales')}" for f, l, *_ in people)
    yield "fr", (f"| {K('Salarié')} | {K('Salaire brut')} | {K('Contrat')} |\n|:--|--:|:-:|\n"
                 + "\n".join(f"| {S(f + ' ' + l)} | {v.int(2100, 6900)} € | {K('CDI')} |" for f, l, *_ in people[:2]))
    yield "en", (f"\"{K('Account')}\",\"Holder\",\"IBAN\"\n" + "\n".join(
        f"\"{n}\",\"{S(l + ', ' + f)}\",\"{S(iban(v, 'ES'))}\"" for n, (f, l, *_) in enumerate(people, 100)))
    yield "fr", "\n".join(f"{n}. {S(l.upper() + ' ' + f)} : {K(s)}" for n, ((f, l, *_), s) in enumerate(zip(people, ["présent", "absent", "excusé"]), 1))
    yield "en", f"{K('host,user,pass,port')}\n{S(v.ip_private())},{S(v.login())},{S(weak(v))},{K('22')}\n{S(v.ip_private())},{S(v.login())},{S(v.password())},{K('2222')}"
    yield "de", (f"{K('Kundennr.;Nachname;Vorname;Geburtsdatum;Ort')}\n"
                 + "\n".join(f"{v.int(10000, 99999)};{S(l)};{S(f)};{S(v.date('{d:02d}.{m:02d}.{y}'))};Kassel" for f, l, *_ in people[:2]))
    yield "en", f"{K('SITE|SSID|KEY|CHANNEL')}\nwarehouse|stock-wifi|{S(v.password_plain())}|{K('36')}\noffice|guest|{S(phrase(v))}|{K('11')}"
    yield "en", f"{S(people[0][0] + ' ' + people[0][1])}      {S(people[0][2])}      {K('Full time')}\n{S(people[1][0] + ' ' + people[1][1])}      {S(people[1][2])}      {K('Part time')}"
    yield "en", f"{K('| Setting | Default | Description |')}\n|---|---|---|\n{K('| session_timeout | 1800 | Seconds before a user is logged out |')}\n{K('| password_min_length | 12 | Minimum number of characters |')}"
    yield "en", f"{K('sku,name,colour,price')}\n{K('4471,Rose garden chair,green,49.90')}\n{K('4472,Oliver desk lamp,white,19.90')}"


def log_lines(v):
    first, last, mail, login = person(v)
    yield "en", f"{K('Jun  3 04:12:07')} gw sshd[{v.digits(5)}]: {K('Accepted publickey for')} {S(login)} from {S(v.ip())} {K('port 51122 ssh2: ED25519')}"
    yield "en", f"{K('Jun  3 04:12:09')} gw sudo:   {S(login)} : {K('TTY=pts/0 ; PWD=/srv/app ; USER=root ; COMMAND=/usr/bin/apt update')}"
    yield "en", f"{K('postfix/smtp')}[2211]: {v.hex(10).upper()}: to=<{S(mail)}>, relay=mx.example.net[{S(v.ip())}]:25, {K('delay=0.42, dsn=2.0.0, status=sent')}"
    yield "en", f"{K('dovecot: imap-login: Disconnected (auth failed, 3 attempts in 12 secs):')} user=<{S(mail)}>, rip={S(v.ip())}"
    yield "en", (f"{K('An account failed to log on.')}\n\nSubject:\n\tAccount Name:\t\t{S(login)}\n\tAccount Domain:\t\tCORP\n{K('Logon Type:')}\t\t\t3\n"
                 f"\tSource Network Address:\t{S(v.ip_private())}\n{K('Status:	0xC000006D')}")
    yield "en", f"{K('[error] 31#31: *482 upstream timed out (110: Connection timed out)')}, client: {S(v.ip())}, request: \"GET /users?email={S(quote(mail, safe=''))} HTTP/1.1\""
    yield "en", (f"{K('org.springframework.security.authentication.BadCredentialsException: Bad credentials')}\n"
                 f"\t{K('at com.example.auth.LoginService.check(LoginService.java:88)')}\nuser: {S(login)}, attempted password: {S(v.password())}")
    yield "en", (f"{K('  File \"/usr/lib/python3.12/smtplib.py\", line 398, in getreply')}\n"
                 f"{K('smtplib.SMTPAuthenticationError:')} (535, b'5.7.8 Error: authentication failed for {S(mail)}')")
    yield "en", f"I0611 08:30:01.112233       1 controller.go:114] \"reconciling\" {K('pod=\"default/api-6d4cf56db6-x2x9k\"')} owner=\"{S(mail)}\""
    yield "en", f"{K('WARN  [http-nio-8080-exec-4]')} {K('c.e.s.PaymentController')} - card {S(v.card())} {K('rejected: insufficient funds')}"
    yield "en", f"{K('kernel: [UFW BLOCK] IN=eth0 OUT=')} MAC={S(v.mac())} SRC={S(v.ip())} DST={S(v.ip_private())} {K('PROTO=TCP DPT=445')}"
    yield "fr", f"{K('12/03/2025 08:14:02')} - {K('Connexion réussie')} - {S(last.upper())} {S(first)} - {K('badge lu porte B')}"
    yield "en", f"{K('level=warn msg=\"slow query\" duration=4.2s rows=18220')} user_email={S(mail)}"
    yield "en", f"{K('npm ERR! code E401')}\n{K('npm ERR! Unable to authenticate, your authentication token seems to be invalid.')}"


def git_material(v):
    first, last, mail, login = person(v)
    yield "en", (f"{K('commit ' + v.hex(40))}\n{K('Merge: ' + v.hex(7) + ' ' + v.hex(7))}\nAuthor: {S(login)} <{S(mail)}>\n\n"
                 f"    {K('fix(auth): keep the session after a password reset')}\n\n    Reviewed-by: {S(first)} {S(last)} <{S(mail)}>")
    yield "en", f"{K('@@ -12,7 +12,7 @@ services:')}\n     {K('restart: always')}\n-      - ADMIN_TOKEN={S(v.token(32))}\n+      - {K('ADMIN_TOKEN=${ADMIN_TOKEN}')}"
    yield "en", f"* {K(v.hex(7))} - {K('bump lodash to 4.17.21')} (2 days ago) <{S(first)} {S(last)}>"
    yield "en", f"^{v.hex(7)} ({S(first)} {S(last)} {K('2024-02-14 11:20:41 +0100')} 42)     {K('return cache.get(key)')}"
    yield "en", f"{K('+++ b/docs/setup.md')}\n{K('@@ -1,3 +1,4 @@')}\n+{K('Copy the file .env.example to .env, then fill in the values.')}\n+Ask {S(first)} for the vpn password, currently {S(weak(v))}"
    yield "en", f"    42\t{S(first)} {S(last)}\n    17\t{S(v.name())}\n     3\t{K('dependabot[bot]')}"
    yield "en", f"git config --global user.name \"{S(first)} {S(last)}\"\ngit config --global user.email {S(mail)}\n{K('git config --global pull.rebase true')}"
    yield "en", f"# CODEOWNERS\n{K('/docs/')} {S(mail)}\n{K('*.tf')} {S('@' + login)}"


# --- documents and conversations ---------------------------------------------------
def emails(v):
    (f1, l1, m1, _), (f2, l2, m2, _) = person(v), person(v)
    yield "fr", (f"De : {S(f1 + ' ' + l1)} <{S(m1)}>\nÀ : {S(f2 + ' ' + l2)} <{S(m2)}>\nCc : {S(v.email())}\n"
                 f"{K('Objet : RE: planning des congés')}\n\n{K('Bonjour, la version corrigée est en pièce jointe.')}\n\n{S(f1)}")
    yield "en", (f"{K('Hi all, the migration is done, no action needed.')}\n\nThanks,\n{S(f1)}\n\n--\n{S(f1 + ' ' + l1)} | {K('Senior Project Manager')}\n"
                 f"M {S(v.phone_uk())} | {S(m1)}\n{S(v.address_en())}, Leeds")
    yield "en", (f"---------- Forwarded message ---------\nFrom: {S(f1 + ' ' + l1)} <{S(m1)}>\n{K('Date: Tue, 4 Jun 2024 at 18:02')}\n"
                 f"To: <{S(m2)}>\n\n> here is the code for the door: {S(v.digits(6))}")
    yield "fr", f"Le mar. 4 juin 2024 à 09:12, {S(f2 + ' ' + l2)} <{S(m2)}> a écrit :\n> {K('Pouvez-vous valider le devis avant jeudi ?')}"
    yield "de", f"Sehr geehrte Frau {S(l1)},\n{K('vielen Dank für Ihre Nachricht.')}\nMit freundlichen Grüßen\n{S(f2 + ' ' + l2)}\nTel. {S('0' + v.digits(3) + ' / ' + v.digits(7))}"
    yield "es", f"Estimado Sr. {S(l1)}:\n{K('Adjunto encontrará el presupuesto solicitado.')}\nUn saludo,\n{S(f2 + ' ' + l2)}\nMóvil: {S('6' + v.digits(2) + ' ' + grouped(v.digits(6), 3))}"
    yield "it", f"Gentile {S(f1 + ' ' + l1)},\n{K('in allegato trova la fattura del mese.')}\nCordiali saluti,\n{S(f2)}\nCell. {S('+39 3' + v.digits(2) + ' ' + v.digits(7))}"
    yield "nl", f"Beste {S(f1)},\n{K('De vergadering is verplaatst naar dinsdag.')}\nGroeten, {S(f2 + ' ' + l2)} ({S('06-' + v.digits(8))})"
    yield "sv", f"Hej {S(f1)}!\n{K('Mötet är flyttat till torsdag.')}\nVänliga hälsningar\n{S(f2 + ' ' + l2)}\n{S('070-' + v.digits(3) + ' ' + v.digits(2) + ' ' + v.digits(2))}"
    yield "en", (f"Return-Path: <{S(m1)}>\nReceived: from pc-{S(v.login())} ([{S(v.ip())}]) {K('by mx.example.com with ESMTPS')}\n"
                 f"{K('MIME-Version: 1.0')}\n{K('Content-Transfer-Encoding: quoted-printable')}")
    yield "fr", f"Absente jusqu'au lundi 12. {K('En cas d’urgence,')} contactez {S(f1 + ' ' + l1)} au {S(v.phone_fr('.'))}."
    yield "en", f"To: \"{S(l1 + ', ' + f1)}\" <{S(m1)}>; \"{S(l2 + ', ' + f2)}\" <{S(m2)}>\n{K('Subject: Invitation: roadmap review')}"


def office_documents(v):
    (f1, l1, m1, g1), (f2, l2, _, _) = person(v), person(v)
    yield "fr", (f"{K('Compte rendu du comité du 12 mars')}\nPrésents : {S(f1 + ' ' + l1)} (DSI), {S(f2 + ' ' + l2)} (RH)\nExcusée : {S(v.name())}\n"
                 f"- {S(f1)} {K('relance le fournisseur avant fin avril')}\n- {K('Prochaine réunion : salle Neptune')}")
    yield "en", f"{K('Action items')}\n[ ] @{S(g1)} to {K('update the runbook')}\n[x] {S(f2)} {S(l2[0] + '.')} {K('booked the meeting room')}"
    yield "fr", f"Entretien annuel de {S(f1 + ' ' + l1)}, matricule {S(v.digits(7))}. {K('Objectifs atteints, souhaite évoluer vers un poste de chef de projet.')}"
    yield "fr", (f"{K('COMPTE RENDU DE CONSULTATION')}\nPatient(e) : {S(l1.upper() + ' ' + f1)}, né(e) le {S(v.date())}\nN° SS : {S(v.nir())}\n"
                 f"{K('Motif : lombalgie aiguë. Paracétamol 1 g x3/j pendant 5 jours.')}\nDr {S(f2 + ' ' + l2)}")
    yield "en", f"Pt {S(l1)}, {S(f1)}, MRN {S(v.digits(8))}, {K('BP 128/82, HR 71, denies chest pain')}. Next of kin: {S(f2 + ' ' + l1)} {S(v.phone_us())}"
    yield "fr", (f"ENTRE LES SOUSSIGNÉS :\n{S(f1 + ' ' + l1)}, demeurant {S(v.address_fr())} à Lyon, ci-après {K('« le Bailleur »')},\n"
                 f"ET {S(f2 + ' ' + l2)}, ci-après {K('« le Preneur »')},\n{K('Article 1. Le présent contrat est régi par le droit français.')}")
    yield "en", f"This Agreement is between {S(f1 + ' ' + l1)} (\"{K('Contractor')}\") and the Client. {K('Governing law: England and Wales. Termination: thirty (30) days written notice.')}"
    yield "en", (f"{S(f1.upper() + ' ' + l1.upper())}\n{S(v.address_en())}, Bristol\n{S(v.phone_uk())} · {S(m1)}\nlinkedin.com/in/{S(ascii_slug(f1) + '-' + ascii_slug(l1) + '-' + v.hex(6))}\n\n"
                 f"{K('EXPERIENCE')}\n{K('Led a team of 8 engineers, reduced build time by 40%. Python, Terraform, Kafka.')}")
    yield "fr", (f"{K('FACTURE')} n° 2024-118\nClient : {S(f1 + ' ' + l1)}\n{S(v.address_fr())}\n35000 Rennes\n{K('Prestation de conseil, 3 jours')}\n"
                 f"{K('TVA 20 %')}\nRèglement par virement : {S(grouped(v.iban_fr()))}")
    yield "en", f"{K('Support ticket #88213')}\nRequester: {S(f1 + ' ' + l1)}\n{K('Priority: high. Printer shows error 0x0000011b since the last Windows update.')}\nCallback: {S(v.phone_us())}"
    yield "fr", f"Par jugement du tribunal, M. {S(f1 + ' ' + l1.upper())} est condamné à verser 1 200 euros à Mme {S(f2 + ' ' + l2.upper())}. {K('Vu les articles 1103 et 1104 du code civil')}"
    yield "es", f"{K('Acta de la reunión')}\nAsistentes: {S(f1 + ' ' + l1)}, {S(f2 + ' ' + l2)}\n{K('Se aprueba el presupuesto por unanimidad.')}"
    yield "nl", f"Werknemer {S(f1 + ' ' + l1)}, BSN {S(bsn_nl(v))}, {K('is per 1 september in dienst als monteur')}."
    yield "fr", f"Arrêt de travail : {S(f1 + ' ' + l1)} {K('est absent depuis lundi')}, son manager {S(f2 + ' ' + l2)} est prévenu. {K('Prévoir un remplaçant pour la paie.')}"


def chats(v):
    (f1, l1, m1, g1), (f2, l2, _, _) = person(v), person(v)
    yield "fr", f"[09:41] {S(f1.lower())}: {K('le build est rouge')}\n[09:42] {S(f2.lower())}: {K('je regarde')}\n[09:44] {S(f2.lower())}: essaye avec {S(weak(v))} comme mdp"
    yield "en", f"{S(f1 + ' ' + l1)}  10:02 AM\n{K('can you restart the runner?')}\n{S(f2 + ' ' + l2)}  10:03 AM\n{K('done')}\npw for the box is {S(v.password_plain())} btw"
    yield "en", f"<{S('xX_' + v.chars(7, LOWER) + '_Xx')}> {K('anyone else getting 502 on the API?')}"
    yield "fr", f"12/04/2025, 18:22 - {S(f1 + ' ' + l1)}: {K('Tu viens ce soir ?')}\n12/04/2025, 18:25 - {S(v.phone_fr_intl())}: {K('oui vers 20 h')}"
    yield "en", f"@{S(g1)} {K('LGTM, merge when CI is green')}\n@here {K('freeze starts at 5pm')}"
    yield "fr", f"slt c {S(f1.lower() + ' ' + l1.lower())} du support, mon 06 c {S(v.phone_fr(''))}, {K('rappelle moi stp')}"
    yield "en", f"hey its {S(f1.lower())} from accounting, cant log in, {K('tried turning it off and on again')} lol. mail is {S(m1)}"
    yield "en", f"U: what's the code?\nA: {S(v.digits(6))}\nU: {K('thanks, it works now')}"
    yield "de", f"[14:07] {S(f1)}: {K('Der Server antwortet nicht mehr')}\n[14:08] {S(f2)}: Passwort ist {S(weak(v))}"


def directory_dumps(v):
    first, last, mail, login = person(v)
    yield "en", f"dn: uid={S(login)},ou=people,dc=example,dc=com\n{K('objectClass: inetOrgPerson')}\ncn: {S(first + ' ' + last)}\nsn: {S(last)}\ngivenName: {S(first)}\nuserPassword: {S('{SSHA}' + v.chars(32, B64))}"
    yield "en", f"cn:: {S(b64(first + ' ' + last))}\nmail: {S(mail)}\n{K('objectClass: person')}"
    yield "en", (f"DistinguishedName : CN={S(first + ' ' + last)},OU=Sales,DC=corp,DC=example\n{K('Enabled           : True')}\nSamAccountName    : {S(login)}\n"
                 f"SID               : S-1-5-21-{S(v.digits(10) + '-' + v.digits(10) + '-' + v.digits(9))}-{v.digits(4)}")
    yield "en", f"{S(login)}:x:1004:1004:{S(first + ' ' + last)},,{S(v.phone_fr(''))}:/home/{S(login)}:/bin/bash\n{K('nobody:x:65534:65534:nobody:/nonexistent:/usr/sbin/nologin')}"
    yield "en", f"{K('daemon:*:19000:0:99999:7:::')}\n{S(login)}:{S('$y$j9T$' + v.chars(22) + '$' + v.chars(43))}:19812:0:99999:7:::"
    yield "en", f"{S('CORP' + BACKSLASH + login)}:1107:{S(v.hex(32))}:{S(v.hex(32))}:::"
    yield "en", f"Host bastion\n  HostName {S(v.ip())}\n  User {S(login)}\n  {K('Port 2222')}\n  {K('IdentityFile ~/.ssh/id_ed25519')}\n  {K('ForwardAgent no')}"
    yield "en", f"{S(v.ip())} {K('ssh-ed25519')} AAAAC3NzaC1lZDI1NTE5AAAA{v.chars(44, B64)}\n[{S(v.ip_private())}]:2222 {K('ssh-rsa')} AAAAB3NzaC1yc2E{v.chars(60, B64)}"
    yield "en", f"ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAA{v.chars(44, B64)} {S(login + '@' + 'macbook-de-' + ascii_slug(first))}"
    yield "en", (f"{K('BEGIN:VCARD')}\n{K('VERSION:3.0')}\nN:{S(last)};{S(first)};;;\nFN:{S(first + ' ' + last)}\nTEL;TYPE=CELL:{S(v.phone_uk())}\n"
                 f"ADR;TYPE=HOME:;;{S(v.address_en())};Leeds;;;\nBDAY:{S(v.date('{y}{m:02d}{d:02d}'))}\n{K('END:VCARD')}")
    yield "en", (f"{K('BEGIN:VEVENT')}\n{K('DTSTART:20240612T130000Z')}\nORGANIZER;CN={S(first + ' ' + last)}:mailto:{S(mail)}\n"
                 f"ATTENDEE;{K('ROLE=REQ-PARTICIPANT')};CN=\"{S(v.name())}\":mailto:{S(v.email())}\n{K('SUMMARY:Sprint review')}")
    yield "en", f"{S(v.ip_private())}  {S('nas.' + v.word() + '.lan')}\n{K('127.0.0.1  localhost')}\n{K('::1        localhost ip6-localhost')}"
    yield "en", f"{K('Join Zoom Meeting')}\nhttps://zoom.us/j/{v.digits(11)}?pwd={S(v.chars(32))}\nPasscode: {S(v.digits(6))}\n{K('Find your local number')}"


# --- people, places, numbers ------------------------------------------------------------
def names_worldwide(v):
    first, last = v.first(), v.last()
    yield "fr", f"c'est {S(v.pick(['Rose Martin', 'Pierre Blanc', 'Olive Fontaine', 'Aimé Boucher', 'Marguerite Petit']))} {K('qui a ouvert la porte')}"
    yield "en", f"{S(v.pick(['Mark Field', 'Grace Hill', 'Will Power', 'April Stone', 'Dawn Rivers', 'Chase Banks']))} {K('will present the results on Thursday')}"
    yield "en", f"{K('Escalated by')} {S(v.pick(['Zhang Wei', 'Trần Thị Hoa', 'Kim Min-seo', 'Suzuki Haruto', 'Nguyễn Văn Đức', 'Oluwaseun Adeyemi']))} {K('during the night shift')}"
    yield "fr", f"Vu avec {S(v.pick(['Mohamed Ould Cheikh', 'Yasmine Bint Saïd', 'Abdelkader El Mansouri', 'Fatima-Zohra Aït Ali']))}, {K('rien à signaler')}."
    yield "en", f"{S(first[0] + '. ' + last)} {K('signed the delivery note')}"
    yield "en", f"{S(last + ', ' + first[0] + '.')} {K('et al. describe the method in section 3')}"
    yield "en", f"{S(first + ' ' + v.pick('ABDEGJKLMRT') + '. ' + last)} {K('joined the board in 2019')}"
    yield "en", f"{S(first)}'s laptop {K('was replaced')}, {S(last)}'s badge {K('was not')}."
    yield "fr", f"le compte de {S(first.lower())} {S(last.lower())} {K('a été fermé hier')}, celui de {S(v.first().lower())} {K('aussi')}"
    yield "fr", f"M. et Mme {S(last)} {K('souhaitent résilier leur abonnement')}."
    yield "fr", f"Me {S(last)}, {K('avocat au barreau')}, représente la veuve {S(v.last())}."
    yield "en", f"{K('Speakers:')} {S(v.name())}/{S(v.name())}/{S(v.name())}"
    yield "en", f"{K('cc')} {S(v.name())} + {S(v.first())}, {K('please review the attached file')}"
    yield "de", f"Herr {S('Dr. ' + last)} und Frau {S(v.last())} {K('haben den Vertrag unterschrieben')}."
    yield "es", f"Doña {S(first + ' ' + last + ' ' + v.last())} {K('solicita una copia del contrato')}."
    yield "it", f"La signora {S(first + ' ' + last)} {K('ha chiamato ieri sera')}."
    yield "da", f"{K('Aftalen er underskrevet af')} {S(first + ' ' + last)} {K('i går')}."
    yield "fr", f"#{S((first + last).replace(' ', '').replace(chr(39), ''))} {K('merci pour ton aide')}"
    yield "en", f"{S(' '.join(last.upper()))} {K('printed on the badge')}"
    yield "en", f"{K('scan')}_{S(ascii_slug(last) + '_' + ascii_slug(first))}_{K('contract_signed.pdf')}"


def phones_sloppy(v):
    yield "fr", f"mon num : {S('06' + v.digits(2) + ' ' + v.digits(3) + ' ' + v.digits(3))}, {K('dispo après 18h')}"
    yield "fr", f"{K('standard')} {S('0033 ' + v.pick('12345') + ' ' + grouped(v.digits(8), 2))} poste {v.digits(3)}"
    yield "fr", f"06 ou 07 ? c'est {S(v.phone_fr('-'))} {K('je crois')}"
    yield "en", f"ring {S('0044 (0)20 ' + v.digits(4) + ' ' + v.digits(4))} {K('and ask for billing')}"
    yield "en", f"{K('text')} {S(str(v.int(201, 989)) + '.' + str(v.int(200, 989)) + '.' + v.digits(4))} {K('when you arrive')}"
    yield "en", f"wa.me/{S('336' + v.digits(8))} {K('or use the contact form')}"
    yield "en", f"<a href=\"tel:{S('+1' + str(v.int(201, 989)) + '555' + v.digits(4))}\">{K('Call us')}</a>"
    yield "de", f"Rückruf unter {S('+49 (0)171-' + v.digits(7))} {K('bitte vor 16 Uhr')}"
    yield "es", f"llámame al {S('+34 6' + v.digits(2) + ' ' + grouped(v.digits(6), 2))} {K('por la tarde')}"
    yield "nl", f"bel {S('+31 6 ' + grouped(v.digits(8), 2))} {K('voor een afspraak')}"
    yield "sv", f"ring {S('+46 70-' + v.digits(3) + ' ' + v.digits(2) + ' ' + v.digits(2))} {K('efter lunch')}"
    yield "en", f"{K('Emergency contact')} (wife): {S('+91 9' + v.digits(4) + ' ' + v.digits(5))}"
    yield "fr", f"fixe {S('05' + v.digits(8))} / port. {S('07' + v.digits(8))} / {K('fax : néant')}"
    yield "fr", f"zéro six, puis {S('/'.join(v.digits(2) for _ in range(4)))} {K('et tu tombes sur lui')}"


def addresses_and_places(v):
    yield "fr", f"{K('Intervention prévue au')} {S(str(v.int(2, 90)) + ' bis, ' + v.pick(['rue du Faubourg', 'route de Fougères', 'cours Gambetta']))}, 3e étage, {K('digicode en panne')}"
    yield "fr", f"j'habite au {S(v.address_fr().lower())} {K('à côté de la boulangerie')}"
    yield "fr", f"adresse;cp;ville\n{S(v.address_fr().upper())};44000;NANTES"
    yield "en", f"{K('Deliver to')} Flat {S(str(v.int(2, 40)) + 'B, ' + v.address_en())}, {S('M' + v.digits(1) + ' ' + v.digits(1) + 'QT')}"
    yield "en", f"{S(v.address_en() + ', Apt ' + v.digits(2))}\nPortland, OR {S('97' + v.digits(3))}\n{K('Leave the parcel with the doorman')}"
    yield "de", f"Lieferadresse: {S(v.pick(['Lindenstraße', 'Goethestr.', 'Am Alten Markt']) + ' ' + str(v.int(2, 140)))}, 50667 Köln, {K('bitte klingeln')}"
    yield "es", f"{K('Domicilio:')} {S(v.pick(['C/ Mayor', 'Avda. de la Constitución', 'Plaza del Sol']) + ', ' + str(v.int(2, 90)) + ', 2º izq.')}, Sevilla"
    yield "it", f"residente in {S(v.pick(['via Garibaldi', 'corso Vittorio Emanuele', 'piazza Dante']) + ' ' + str(v.int(2, 90)))}, Torino"
    yield "nl", f"woont op {S(v.pick(['Keizersgracht', 'Dorpsstraat', 'Stationsweg']) + ' ' + str(v.int(2, 400)) + '-II')}, {K('tweede deur links')}"
    yield "en", f"https://maps.example.com/?q={S('48.' + v.digits(6) + ',2.' + v.digits(6))}&{K('zoom=17')}"
    yield "en", f"{{\"lat\": {S('45.' + v.digits(6))}, \"lon\": {S('4.' + v.digits(6))}, {K(chr(34) + 'accuracy' + chr(34) + ': 12')}}}"
    yield "en", K("The eu-paris-1 region and the london-edge cluster are healthy; Geneva and Amsterdam will be added in Q3.")
    yield "fr", K("La conférence aura lieu à Bordeaux, puis à Lille, avec un direct depuis Montréal.")


def identity_numbers(v):
    nir = v.nir()
    yield "fr", f"{K('sécu')} {S(nir[:13])} {K('clé')} {S(nir[13:])}"
    yield "nl", f"burgerservicenummer {S(bsn_nl(v))} {K('is gecontroleerd')}"
    yield "sv", f"{K('kundens personnummer är')} {S(personnummer_se(v))}"
    yield "fi", f"henkilötunnus {S(hetu_fi(v))} {K('tarkistettu')}"
    yield "es", f"{K('Titular con')} NIE {S(nie_es(v))} y DNI anterior {S(v.dni_es().lower())}"
    yield "pl", f"PESEL: {S(pesel_pl(v))}, {K('dane zweryfikowane')}"
    yield "en", f"{K('Canadian')} SIN {S(sin_ca(v))} {K('entered twice')}"
    yield "en", f"nino: {S(grouped(v.nino_uk(), 2))}, {K('tax code 1257L')}"
    yield "fr", f"permis de conduire n° {S(v.digits(12))}, carte d'identité {S(v.chars(9, UPPER_DIGITS))}, {K('copies jointes au dossier')}"


def birth_dates_in_prose(v):
    yield "fr", f"elle est née un {S(v.date('{d} {fr} {y}'))}, {K('donc majeure au moment des faits')}"
    yield "fr", f"anniversaire de {S(v.name())} : {S(v.date('{d:02d}.{m:02d}.{y}'))} {K('(contrat signé le 12/05/2023)')}"
    yield "en", f"{S(v.name())} (b. {S(v.date('{d} {en} {y}'))}) {K('was enrolled on 3 March 2024')}"
    yield "de", f"geb. am {S(v.date('{d:02d}.{m:02d}.{y}'))} in Bremen, {K('Termin am 04.06.2024')}"
    yield "es", f"nacido el {S(v.date('{d:02d}-{m:02d}-{y}'))}, {K('alta el 10-06-2024')}"
    yield "en", K("The company was founded on 12 March 1987 and version 4.0 was released on 2024-05-30.")


def bank_details(v):
    card = v.card()
    yield "en", f"{K('Card on file')} {S(card)} exp {S(f'{v.int(1, 12):02d}/{v.int(27, 31)}')} cvc {S(v.digits(3))}"
    yield "nl", f"graag overmaken naar {S(grouped(iban(v, 'NL', 'RABO')))} {K('onder vermelding van het factuurnummer')}"
    yield "fr", f"RIB : banque 30004, guichet {S(v.digits(5))}, compte {S(v.digits(11))}, clé {S(v.digits(2))} {K('(compte courant)')}"
    yield "en", f"sort code {S('-'.join(v.digits(2) for _ in range(3)))}, account {S(v.digits(8))}, {K('reference INVOICE')}"
    yield "en", f"routing {S(v.digits(9))} / acct {S(v.digits(10))} {K('for the ACH transfer')}"
    yield "fr", f"iban {S(iban(v, 'BE').lower())} {K('à utiliser pour les remboursements')}"
    yield "en", f"btc payout wallet {S('bc1q' + v.chars(38, 'qpzry9x8gf2tvdw0s3jn54khce6mua7l'))}, {K('network fee 0.0002')}"


def spoken_passwords(v):
    yield "en", f"{K('the wifi password?')} it's {S(weak(v))}"
    yield "fr", f"pour le mot de passe j'ai mis {S(weak(v))}, {K('on changera lundi')}"
    yield "en", f"{K('old password stopped working,')} new one: {S(v.password_plain())}"
    yield "fr", f"{K('connexion au NAS')} : {S(v.login())} et {S(weak(v))} comme mot de passe"
    yield "en", f"My password is \"{S(phrase(v))}\" {K('and the form says it is too long')}"
    yield "fr", f"la phrase secrète est : {S(phrase(v, '-'))} {K('(tout en minuscules)')}"
    yield "fr", f"{K('le code de la porte')} c'est {S(v.digits(4) + v.pick('AB'))}, {K('entrée côté parking')}"
    yield "en", f"{K('voicemail')} pin: {S(' '.join(v.digits(4)))}"
    yield "en", f"The password was {S(weak(v))} but I reset it, now it is {S(v.password())}."
    yield "en", f"passwords to try: {S(weak(v))}, {S(v.password_plain())}, {S(v.password())}"
    yield "es", f"la contraseña del router es {S(weak(v))} {K('y el usuario es admin')}"
    yield "it", f"la password del portale è {S(v.password_plain())}, {K('scade tra un mese')}"
    yield "nl", f"het wachtwoord is {S(weak(v))}, {K('graag niet doorsturen')}"
    yield "en", f"{K('seed phrase for the test wallet')}:\n{S(phrase(v) + ' ' + phrase(v))}"


def hidden_values(v):
    first, last, mail, _ = person(v)
    name, pw, ip = f"{first} {last}", v.password(), v.ip_private()
    yield "en", f"{K('hexdump')} {S(('password=' + pw).encode().hex())}"
    yield "fr", f"{{\"client\":\"{S(unicode_escaped(name))}\",{K(chr(34) + 'page' + chr(34) + ':1')}}}"
    yield "fr", f"Subject: =?UTF-8?B?{S(b64('Dossier ' + name))}?=\n{K('Content-Type: text/plain; charset=UTF-8')}"
    encoded_name = quopri.encodestring(("Zoé " + last).encode()).decode()
    yield "fr", f"{K('Content-Transfer-Encoding: quoted-printable')}\n\nBonjour {S(encoded_name)},"
    yield "en", f"<p>{S(html.escape(first) + '&nbsp;' + html.escape(last))}</p><p>{S(''.join(f'&#{ord(c)};' for c in mail))}</p>"
    double = base64.b64encode(b64("login=ops pass=" + pw).encode()).decode()
    yield "en", f"{K('encoded twice:')} {S(double)}"
    yield "en", f"mail: {S(' '.join(mail))}"
    yield "fr", f"tel {S(' '.join(v.phone_fr('')))} {K('avec des espaces')}"
    half = len(mail) // 2
    yield "en", f"{K('wrapped by the terminal')}\n{S(mail[:half])}{BACKSLASH}\n{S(mail[half:])}"
    yield "fr", f"{S(first + chr(0x2060) + ' ' + last[:3] + chr(0x200b) + last[3:])} {K('a validé la commande')}"
    yield "en", f"{K('ping')} {S(chr(0x202e) + ip[::-1] + chr(0x202c))} {K('shown right to left')}"
    wide = "".join(chr(ord(c) + 0xFEE0) if "!" <= c <= "~" else c for c in mail)
    yield "en", f"{K('full width')} {S(wide)}"
    yield "fr", f"dossier {S(unicodedata.normalize('NFD', name))} {K('transmis au service')}"
    yield "en", f"{K('decimal form')} http://{S(int.from_bytes(bytes(map(int, ip.split('.'))), 'big'))}/{K('status')}"


# --- look-alikes that must survive ---------------------------------------------------------
def harmless_code(v):
    yield "en", K("user_session_timeout = settings.DEFAULT_SESSION_TIMEOUT * 60")
    yield "en", K("func (s *TokenStore) RefreshAccessToken(ctx context.Context) (*Token, error) {")
    yield "en", K("PASSWORD_REGEX = r'^(?=.*[A-Z])(?=.*[0-9])[A-Za-z0-9!@#$%]{12,64}$'")
    yield "en", K(".user-profile__phone--active:hover { margin: 0 auto 12px; color: #c0ffee; transition: all 200ms ease-in-out; }")
    yield "en", K("import { AuthenticationServiceFactory } from '@/services/authentication/AuthenticationServiceFactory';")
    yield "en", K("<input type=\"password\" name=\"new_password\" placeholder=\"At least 12 characters\" autocomplete=\"new-password\">")
    yield "en", K("SELECT u.first_name, u.last_name, count(*) FROM users u JOIN orders o ON o.user_id = u.id GROUP BY 1, 2;")
    yield "en", K("secret_key = os.getenv(\"SECRET_KEY\") or secrets.token_urlsafe(32)")
    yield "en", K("git rebase --onto main feature/login-page~3 && cargo build --release --target x86_64-unknown-linux-musl")


def harmless_identifiers(v):
    yield "en", K(f"go.sum: golang.org/x/crypto v0.21.0 h1:{v.chars(43, B64)}=")
    yield "en", K(f"\"integrity\": \"sha512-{v.chars(86, B64)}==\"")
    yield "en", K(f"container {v.hex(12)} exited (0) 4 minutes ago, image postgres:16.3-alpine, 0.0.0.0:5433->5432/tcp")
    yield "en", K(f"traceparent: 00-{v.hex(32)}-{v.hex(16)}-01")
    yield "en", K("md5 of the empty string is d41d8cd98f00b204e9800998ecf8427e")
    yield "en", K("bind 0.0.0.0, listen on 127.0.0.1:9090, mask 255.255.255.0, resolver 8.8.8.8")
    yield "en", K("part number 4711-0815-22, 1920x1080, 60 fps, 3.14159265358979, 6.02e23, 18446744073709551615")
    yield "en", K("if 3x + 12 = 48 then x = 12; the sum 1250 + 3750 equals 5000")


def placeholders(v):
    yield "en", K("curl -H \"Authorization: Bearer <YOUR_TOKEN>\" https://api.example.com/v1/models")
    yield "en", K("password: ${DB_PASSWORD:?missing}\napi_key: {{ .Values.apiKey }}\ntoken: $(cat /run/secrets/token)")
    yield "en", K("API_KEY=your-api-key-here\nSECRET=xxxxxxxxxxxxxxxx\nPASSWORD=changeme")
    yield "en", K("password: ********\ntoken: [REDACTED]\nsecret: null")
    yield "fr", K("Bonjour {prenom}, votre code est [CODE]. Remplacez NOM_UTILISATEUR par votre identifiant.")
    yield "en", K("password = var.db_password\nsecret = data.vault_generic_secret.app.data[\"value\"]")


def harmless_prose(v):
    yield "fr", K("La rose est une fleur, l'olive pousse au soleil et la marguerite se cueille en avril.")
    yield "en", K("The mark on the bill will fade; grace periods end in May, and the hope is to chase fewer invoices.")
    yield "en", K("Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor incididunt ut labore.")
    yield "en", K("Error: ENOENT: no such file or directory, open 'package.json'. Run the command from the project root.")
    yield "en", K("What is the difference between a password hash and a token signature? Explain salting in two sentences.")
    yield "fr", K("Votre mot de passe expire dans 5 jours. Le nouveau mot de passe doit être différent des trois précédents.")
    yield "en", K("Jenkins, Grafana, Redis, Apache Cassandra, Ruby, Julia and Ada are tools or languages, not colleagues.")
    yield "de", K("Das Passwort muss mindestens zwölf Zeichen lang sein und darf nicht mehrfach verwendet werden.")


CATEGORIES = [
    unfamiliar_tokens, env_layouts, yaml_layouts, json_layouts, infra_files, shell_sessions, dsn_variants, http_captures,
    source_code, network_gear, sql_results, delimited_tables, log_lines, git_material, emails, office_documents, chats,
    directory_dumps, names_worldwide, phones_sloppy, addresses_and_places, identity_numbers, birth_dates_in_prose,
    bank_details, spoken_passwords, hidden_values, harmless_code, harmless_identifiers, placeholders, harmless_prose,
]
