"""Tuned split: the formats the engine is developed against.

Each function yields (lang, annotated text) pairs; `build.py` calls it several
times with fresh values. Held-out formats live in heldout.py and are never used
to develop the engine.
"""
import html
import json
import urllib.parse

from tools.corpus.model import K, S
from tools.corpus.values import PROVIDER_SECRETS, b64, grouped, grouped_nir

quote = urllib.parse.quote


# --- secrets in configuration and code ------------------------------------------
def env_files(v):
    yield "en", f"{K('DB_PASSWORD=')}{S(v.password())}"
    yield "en", f"export {K('PGPASSWORD=')}{S(v.password_plain())}"
    yield "en", f"{K('APP_ENV=production')}\nJWT_SECRET={S(v.token(32))}\n{K('LOG_LEVEL=info')}"
    yield "en", f"MAIL_PASSWORD='{S(v.password())}'  {K('# smtp relay')}"
    yield "en", f"REDIS_URL=redis://:{S(v.token(20))}@cache:6379/0"
    yield "en", f"AWS_SECRET_ACCESS_KEY={S(v.chars(40))}\n{K('AWS_DEFAULT_REGION=eu-west-3')}"
    yield "en", f"DJANGO_SECRET_KEY='{S(v.chars(20) + '^&$' + v.chars(20) + '#(')}'"
    yield "en", f"set {K('API_TOKEN=')}{S(v.token(24))}"
    yield "en", f"ENV ADMIN_PASS {S(v.password())}"


def yaml_files(v):
    yield "en", f"database:\n  {K('host: localhost')}\n  db_password: {S(v.password())}\n  {K('pool_size: 10')}"
    yield "fr", f"  {K('mot_de_passe:')} {S(v.password())}"
    yield "en", f"    - name: DB_PASSWORD\n      value: {S(v.password())}\n    - {K('name: LOG_LEVEL')}\n      {K('value: debug')}"
    yield "en", f"  client-secret: \"{S(v.token(32))}\""
    yield "en", f"kind: Secret\ndata:\n  password: {S(b64(v.password()))}"
    yield "en", f"smtp_password: |\n  {S(v.password())}\n{K('smtp_port: 587')}"
    yield "en", f"  apiKey: {S(v.token(28))}\n  {K('replicas: 3')}"
    yield "en", f"root_password: '{S('it s ' + v.password())}'"


def json_files(v):
    yield "en", f'{{{K(chr(34) + "user" + chr(34))}: "svc", "password": "{S(v.password())}"}}'
    yield "en", f'{{"db":{{"host":"localhost","passwd":"{S(v.password())}","port":5432}}}}'
    yield "en", f'"clientSecret": "{S(v.token(40))}", {K(chr(34) + "enabled" + chr(34) + ": true")}'
    yield "en", f'"refresh_token":"{S(v.token(64))}"'
    yield "en", '{"log":"login failed {\\"password\\": \\"' + S(v.password()) + '\\"}"}'
    yield "en", f'{{"Env":["{K("PATH=/usr/bin")}","POSTGRES_PASSWORD={S(v.password_plain())}"]}}'
    yield "en", json.dumps({"private_key": "@@"}).replace("@@", S(v.pem("PRIVATE").replace("\n", "\\n")))


def toml_hcl_ini_xml(v):
    yield "en", f"[database]\n{K('server = ')}\"localhost\"\npassword = \"{S(v.password())}\""
    yield "en", f"variable \"db\" {{\n  admin_password = \"{S(v.password())}\"\n  {K('count = 2')}\n}}"
    yield "en", f"[mysqld]\n{K('port=3306')}\n[client]\npassword={S(v.password())}"
    yield "en", f"<user>svc-backup</user><password>{S(v.password())}</password>"
    yield "en", f'<add key="SmtpPassword" value="{S(v.password())}" />'
    yield "en", f'<property name="hibernate.connection.password">{S(v.password())}</property>'
    yield "en", f"spring.datasource.password={S(v.password())}\n{K('spring.jpa.show-sql=true')}"
    yield "en", f"requirepass {S(v.token(24))}"


def cli_flags(v):
    yield "en", f"{K('mysql -u root')} -p{S(v.password_plain())} {K('clients')}"
    yield "en", f"mysqldump --password={S(v.password())} {K('--single-transaction')} shop"
    yield "en", f"sshpass -p '{S(v.password())}' ssh deploy@{S(v.ip_private())}"
    yield "en", f"curl -u admin:{S(v.password())} {K('https://example.com/health')}"
    yield "en", f"docker login -u ci --password {S(v.token(24))} {K('registry.example.com')}"
    yield "en", f"redis-cli -a {S(v.token(18))} {K('ping')}"
    yield "en", f"vault login --token {S(v.token(26))}"
    yield "en", f"ldapsearch -x -D cn=admin -w {S(v.password())} {K('-b dc=example')}"
    yield "en", f"openssl enc -aes-256-cbc -pass pass:{S(v.password())} {K('-in dump.sql')}"


def connection_strings(v):
    yield "en", f"postgres://app:{S(v.token(14))}@db:5432/{K('prod')}"
    yield "en", f"mongodb+srv://root:{S(quote(v.password(), safe=''))}@cluster0.example.net/admin"
    yield "en", f"Server=tcp:localhost,1433;User ID=sa;Password={S(v.password())};{K('Encrypt=true')}"
    yield "en", f"amqp://guest:{S(v.password())}@rabbit:5672/%2f"
    yield "en", f"DefaultEndpointsProtocol=https;AccountName=demo;AccountKey={S(b64(v.chars(48)))};EndpointSuffix=core.windows.net"
    yield "en", f"jdbc:mysql://localhost/shop?user=app&password={S(v.token(16))}&{K('useSSL=true')}"
    yield "en", f"https://{S(v.hex(32))}@o{v.digits(5)}.ingest.example.io/42"


def http_headers(v):
    yield "en", f"{K('Authorization: Basic')} {S(b64('admin:' + v.password()))}"
    yield "en", f"{K('Authorization: Bearer')} {S(v.token(48))}\n{K('Accept: application/json')}"
    yield "en", f"X-Api-Key: {S(v.token(32))}"
    yield "en", f"{K('Cookie:')} sessionid={S(v.token(32))}; csrftoken={S(v.token(32))}"
    yield "en", f"Set-Cookie: JSESSIONID={S(v.hex(32).upper())}; {K('Path=/; HttpOnly')}"
    yield "en", f"curl -H 'Authorization: token {S(v.token(40))}' {K('https://api.example.com/v1/items')}"
    yield "en", f"GET /cb?code={S(v.token(30))}&access_token={S(v.token(30))} HTTP/1.1"
    yield "en", f"proxy-authorization: Basic {S(b64('u:' + v.password_plain()))}"


def provider_tokens(v):
    for provider in PROVIDER_SECRETS:
        yield "en", f"{K('key')} {S(v.secret(provider))} {K('leaked in CI')}"
    yield "en", f"{K('tok')} {S(v.jwt())}"
    yield "en", f"https://hooks.slack.com/services/{S('T' + v.chars(8).upper() + '/B' + v.chars(8).upper() + '/' + v.token(24))}"
    yield "en", f"https://api.telegram.org/bot{S(v.digits(10) + ':AA' + v.token(33))}/getMe"


def private_keys(v):
    yield "en", S(v.pem())
    yield "en", f"{K('key file:')}\n{S(v.pem('OPENSSH PRIVATE'))}\n{K('end of file')}"
    body = v.pem("EC PRIVATE").rsplit("\n", 1)[0]
    yield "en", f"{K('truncated paste')}\n{S(body)}"
    yield "en", f"root:{S('$6$' + v.chars(8) + '$' + v.chars(86))}:19000:0:99999:7:::"
    yield "en", f"admin:{S('$2b$12$' + v.chars(53))}"


def secrets_in_prose(v):
    yield "fr", f"{K('le mot de passe du vpn')} c'est {S(v.password())} {K('pour info')}"
    yield "fr", f"Le mot de passe temporaire est {S(v.password())}, {K('pense à le changer')}."
    yield "fr", f"mdp : {S(v.password())}"
    yield "fr", f"identifiants : admin / {S(v.password())}"
    yield "fr", f"Voici le code wifi : {S(v.password_plain())}"
    yield "en", f"{K('The admin password is')} {S(v.password())}, {K('please rotate it')}."
    yield "en", f"I changed the password to {S(v.password())} {K('yesterday')}"
    yield "en", f"login: svc pass: {S(v.password())}"
    yield "en", f"use {S(v.password())} as the password {K('for staging')}"
    yield "en", f"my PIN is {S(v.digits(4))} {K('and it still fails')}"


def secrets_in_code(v):
    yield "en", f"{K('client = connect(')}host='localhost', password='{S(v.password())}')"
    yield "en", f"const apiKey = \"{S(v.token(36))}\";"
    yield "en", f"define('DB_PASSWORD', '{S(v.password())}');"
    yield "en", f"  'password' => '{S(v.password())}',"
    yield "en", f"builder.setPassword(\"{S(v.password())}\");"
    yield "en", f"CREATE USER app WITH PASSWORD '{S(v.password())}';"
    yield "en", f"CREATE USER 'app'@'%' IDENTIFIED BY '{S(v.password())}';"
    yield "en", f"String token = \"{S(v.token(40))}\"; {K('// TODO move to vault')}"
    yield "en", f"{K('-')}  password: {S(v.password())}\n{K('+')}  password: {S(v.password())}"


# --- encodings and evasion --------------------------------------------------------
def encoded_values(v):
    mail, name, pw = v.email(), v.name(), v.password()
    yield "en", f"GET /u?{K('x')}={S(quote(mail, safe=''))}"
    yield "en", f"/search?q={S(quote(name))}&{K('page=2')}"
    yield "en", f"{K('redirect=')}https%3A%2F%2Fx.io%2F%3Fmail%3D{S(quote(quote(mail, safe=''), safe=''))}"
    yield "en", f"<td>{S(mail.replace('@', '&#64;'))}</td>"
    yield "en", f"<a href='x'>{S(html.escape(v.phone_fr()).replace(' ', '&nbsp;'))}</a>"
    yield "en", f"{{\"m\":\"{S(mail.replace('@', chr(92) + 'u0040'))}\"}}"
    yield "en", f"{K('payload')} {S(b64('user=' + mail + ' password=' + pw))}"
    yield "fr", f"{K('blob')} {S(b64('Dossier de ' + name + ', tel ' + v.phone_fr()))}"
    yield "en", f"{K('mail')} {S(mail.replace('@', ' at ').replace('.com', ' dot com'))}"
    yield "en", f"{K('mail')} {S(mail.replace('@', '[at]').replace('.com', '[dot]com'))}"
    yield "en", f"{K('ioc')} {S(v.ip().replace('.', '[.]'))}"


def invisible_and_lookalike(v):
    mail, ip, ib, pw = v.email(), v.ip_private(), v.iban_fr(), v.token(24)
    yield "en", f"{K('host')} {S(ip[:4] + chr(0x200b) + ip[4:])} {K('down')}"
    yield "en", f"{K('mail')} {S(mail[:5] + chr(0x200d) + mail[5:])}"
    yield "fr", f"virement {S(grouped(ib, 4, chr(0xa0)))} {K('ok')}"
    yield "fr", f"rappeler {S(v.phone_fr(chr(0x202f)))}"
    yield "en", f"{K('mail')} {S(mail.replace('a', 'а').replace('e', 'е').replace('o', 'о'))}"
    yield "en", f"{K('ip')} {S(ip.translate({ord(c): 0xFF10 + int(c) for c in '0123456789'}))}"
    yield "en", f"pass\u200bword={S(pw)}"
    yield "en", f"{K('tag')} {S(mail[:3] + chr(0xad) + mail[3:])}"


def split_over_lines(v):
    ib, tok, nir, card = v.iban_fr(), v.secret("github_classic"), v.nir(), grouped(v.card())
    yield "fr", f"IBAN {S(ib[:14])}\n{S(ib[14:])}"
    yield "fr", f"virement vers {S(grouped(ib)[:19])}\n{S(grouped(ib)[20:])} {K('merci')}"
    yield "en", f"token {S(tok[:22])}\n{S(tok[22:])}"
    yield "fr", f"NIR {S(nir[:7])}\n{S(nir[7:])}"
    yield "en", f"card {S(card[:9])}\n{S(card[10:])}"
    yield "en", f"> {S(tok[:20])}\n> {S(tok[20:])}"
    yield "en", f"password:\n{S(v.password())}"


# --- identity ----------------------------------------------------------------------
def names_fr(v):
    yield "fr", f"Le dossier de {S(v.name())} est bloqué depuis hier."
    yield "fr", f"j'ai eu {S(v.name().lower())} au téléphone ce matin"
    yield "fr", f"RELANCE CLIENT {S(v.name().upper())} AVANT VENDREDI"
    yield "fr", f"    # TODO {K('demander à')} {S(v.name())} {K('pourquoi ce cas existe')}"
    yield "fr", f"Bonjour {S(v.first())},\n{K('Merci pour votre retour.')}\nCordialement,\n{S(v.name())}"
    yield "fr", f"Mme {S(v.last().upper())} {S(v.first())} a signé le bail."
    yield "fr", f"Patient : {S(v.last())} {S(v.first())}, {K('admis aux urgences')}"
    yield "fr", f"Réunion avec {S(v.name())}, {S(v.name())} et {S(v.name())} {K('demain à 14h')}."
    yield "fr", f"Monsieur {S(v.last())} conteste la facture."


def names_en(v):
    yield "en", f"Please call {S(v.name())} back about the refund."
    yield "en", f"ticket assigned to {S(v.name().lower())} since monday"
    yield "en", f"{S(v.name())} approved the merge request {K('after the second review')}."
    yield "en", f"From: {S(v.name())} <{S(v.email())}>\n{K('Subject: quarterly report')}"
    yield "en", f"Author: {S(v.name())} <{S(v.email())}>\n{K('Date:   Mon Jun 3 10:12:44 2024 +0200')}"
    yield "en", f"Dear Mr {S(v.last())},\n{K('Thank you for your order.')}\nBest regards,\n{S(v.name())}"
    yield "en", f"URGENT: {S(v.name().upper())} CANNOT LOG IN"
    yield "en", f"Employee {S(v.last())}, {S(v.first())} {K('is on leave')}"


def keyed_identity(v):
    yield "en", f'{{"first_name":"{S(v.first())}","last_name":"{S(v.last().upper())}","{K("active")}":true}}'
    yield "en", f'{{"customerName": "{S(v.name())}", "phone": "{S(v.digits(9))}"}}'
    yield "fr", f"nom: {S(v.last())}\nprénom: {S(v.first())}\n{K('statut: actif')}"
    yield "fr", f"Nom : {S(v.last())} | Prénom : {S(v.first())} | {K('Service : RH')}"
    yield "en", f"user={S(v.login())} {K('action=login status=ok')}"
    yield "en", f"<customer><name>{S(v.name())}</name><{K('tier')}>gold</tier></customer>"
    yield "en", f"{K('path')} /home/{S(v.login())}/projects/app/main.py"
    yield "en", f"C:\\Users\\{S(v.login())}\\Documents\\{K('report.docx')}"


def dates_of_birth(v):
    yield "fr", f"née le {S(v.date())} à Albi"
    yield "fr", f"{K('Date de naissance :')} {S(v.date())}"
    yield "fr", f"Patient né le {S(v.date('{d} {fr} {y}'))}, {K('suivi depuis 2021')}"
    yield "en", f"{K('DOB:')} {S(v.date('{m:02d}/{d:02d}/{y}'))}"
    yield "en", f"born on {S(v.date('{en} {d}, {y}'))} in London"
    yield "en", f'{{"birth_date": "{S(v.date("{y}-{m:02d}-{d:02d}"))}"}}'


def phones(v):
    yield "fr", f"rappeler {S(v.phone_fr('.'))}"
    yield "fr", f"rappeler {S(v.phone_fr_intl())} {K('avant midi')}"
    yield "fr", f"tél. {S(v.phone_fr(''))}"
    yield "en", f"call {S('+45 ' + grouped(v.digits(8), 2))}"
    yield "en", f"mobile {S(v.phone_uk())}"
    yield "en", f"call me at {S(v.phone_us())} {K('tonight')}"
    yield "en", f"phone: {S('+1-' + str(v.int(201, 989)) + '-555-' + v.digits(4))}"
    yield "fr", f"joignable au {S('+33 (0)6 ' + grouped(v.digits(8), 2))}"
    yield "en", f"reach us on {S('+49 30 ' + v.digits(8))}"


def postal_addresses(v):
    yield "fr", f"habite {S(v.address_fr())}, 31400 Toulouse"
    yield "fr", f"Livraison : {S(v.address_fr())}\n{S(v.pick(['69003 Lyon', '44000 Nantes']))}"
    yield "en", f"ship to {S(v.address_en())}, London"
    yield "en", f'{{"address": "{S(v.address_en())}"}}'
    yield "en", f"position {S(f'43.{v.digits(5)}, 1.{v.digits(5)}')} {K('logged')}"


def financial(v):
    ib = v.iban_fr()
    yield "fr", f"virement {S(ib)} {K('ok')}"
    yield "fr", f"virement {S(grouped(ib))} {K('ok')}"
    yield "en", f"refund to {S(grouped(v.iban_de()))}"
    yield "en", f"{K('card')} {S(grouped(v.card()))} {K('declined')}"
    yield "en", f"pan={S(v.card())} cvv={S(v.digits(3))}"
    yield "en", f"{K('charged')} {S(grouped(v.card(), 4, '-'))}"


def national_ids(v):
    yield "fr", f"assuré {S(v.nir())} {K('ok')}"
    yield "fr", f"assuré {S(grouped_nir(v.nir()))} {K('ok')}"
    yield "en", f"SSN {S(v.ssn_us())} {K('on file')}"
    yield "en", f"{K('CPR')} {S(v.cpr_dk())}"
    yield "en", f"NI number {S(v.nino_uk())}"
    yield "en", f"DNI {S(v.dni_es())}"
    yield "fr", f"registre national {S(v.nrn_be())}"
    yield "fr", f"numéro AVS {S(v.ahv_ch())}"
    yield "fr", f"passeport n° {S(v.passport_fr())}"


def network(v):
    yield "en", f"http://{S(v.ip_private())}:8080/{K('admin')}"
    yield "en", f"{K('dev')} {S(v.mac())} up"
    yield "en", f"{K('dev')} {S(v.mac('-').upper())} up"
    yield "en", f"ssh {S(v.host())}"
    yield "en", f"{K('peer')} {S(v.ipv6())} {K('unreachable')}"
    yield "en", f"{K('arp')} {S(grouped(v.hex(12), 4, '.'))} {K('vlan 12')}"
    yield "en", f"root@{S(v.host())}:~# {K('systemctl restart nginx')}"


# --- composite documents ------------------------------------------------------------
def tabular(v):
    rows = [(v.int(1000, 9999), v.last(), v.first(), v.date(), v.password()) for _ in range(2)]
    body = "\n".join(f"{i};{S(l)};{S(f)};{S(d)};{S(p)};{K('actif')}" for i, l, f, d, p in rows)
    yield "fr", f"{K('id;nom;prenom;date_naissance;mot_de_passe;statut')}\n{body}"
    yield "fr", f"4512;{S(v.name())};{K('actif;2024')}"
    yield "en", f"{K('id,email,full_name,plan')}\n1,{S(v.email())},{S(v.name())},{K('gold')}\n2,{S(v.email())},{S(v.name())},free"
    yield "en", f"| {K('user')} | password |\n|---|---|\n| {S(v.login())} | {S(v.password())} |"
    yield "en", (f"INSERT INTO users (id, first_name, last_name, password, {K('status')}) VALUES "
                 f"(1, '{S(v.first())}', '{S(v.last().replace(chr(39), ''))}', '{S(v.password())}', 'active');")
    yield "en", (f"COPY public.users (id, login, passwd, created_at) FROM stdin;\n"
                 f"7\t{S(v.login())}\t{S(v.password())}\t{K('2024-01-02')}\n\\.")


def logs_and_traces(v):
    yield "en", (f"{K('java.sql.SQLException: Access denied')} for user '{S(v.login())}'@'{S(v.ip_private())}'\n"
                 f"\tat {K('com.example.Dao.open(Dao.java:42)')}")
    yield "en", (f"{K('Traceback (most recent call last):')}\n  File \"/home/{S(v.login())}/app.py\", line 3, in <module>\n"
                 f"{K('ValueError:')} bad token {S(v.secret('gitlab'))}")
    yield "en", f"{K('2024-06-01 10:00:00')} {K('INFO')} reset mail sent to {S(v.email())} from {S(v.ip())}"
    yield "en", (f"{S(v.ip())} - - [10/Jun/2024:10:00:00 +0200] \"GET /?token={S(v.token(32))} HTTP/1.1\" 200 12 \"-\" "
                 f"\"{K('Mozilla/5.0 (X11; Linux x86_64) Gecko/20100101')}\"")
    yield "en", (f"{K('diff --git a/config.py b/config.py')}\n{K('index 83db48f..bf269f4 100644')}\n--- a/config.py\n"
                 f"-SECRET_KEY = '{S(v.token(40))}'\n+SECRET_KEY = os.environ['SECRET_KEY']")
    yield "en", f"{K('Failed password for')} {S(v.login())} from {S(v.ip())} {K('port 22 ssh2')}"


def tickets(v):
    name = v.name()
    yield "fr", (f"{K('Objet : accès refusé')}\nBonjour,\nJe suis {S(name)}, joignable au {S(v.phone_fr())} ou {S(v.email())}.\n"
                 f"{K('Je ne peux plus me connecter depuis ce matin.')}\nMon mot de passe actuel est {S(v.password())}.")
    yield "en", (f"{K('Customer cannot pay.')} Name {S(v.name())}, card {S(grouped(v.card()))}, "
                 f"billing address {S(v.address_en())}. {K('Escalate to tier 2.')}")


# --- look-alikes that must survive ----------------------------------------------------
def safe_identifiers(v):
    yield "en", K(f"request_id={v.uuid()} handled in 12ms")
    yield "en", K(f"trace {v.uuid()} closed")
    yield "en", K(f"commit {v.hex(40)}")
    yield "en", K(f"{v.hex(7)} fix: handle empty body")
    yield "en", K(f"image: nginx@sha256:{v.hex(64)}")
    yield "en", K(f"index {v.hex(7)}..{v.hex(7)} 100644")
    yield "en", K("color: #1e90ff; background: #fafafa")
    yield "en", K("upgrade from v1.2.3.4 to 2.0.0-rc.1")
    yield "en", K(f"etag: \"{v.hex(32)}\"")
    yield "en", K(f"checksum sha1 {v.hex(40)}")


def safe_code(v):
    yield "en", K("def test_user_can_login_with_valid_credentials_and_redirect(client):")
    yield "en", K("password = get_password_from_vault(settings)")
    yield "en", K("token = request.headers.get('Authorization')")
    yield "en", K("password: str = Field(min_length=12)")
    yield "en", K("const { password, token } = req.body;")
    yield "en", K("max_tokens=4096, temperature=0.2")
    yield "en", K("DB_PASSWORD=${DB_PASSWORD}")
    yield "en", K("password: {{ vault_db_password }}")
    yield "en", K("if (!user.password) throw new MissingPasswordError();")
    yield "en", K("from django.contrib.auth.password_validation import validate_password")
    yield "en", K("public class AbstractAuthenticationProcessingFilterConfigurer extends HttpConfigurer {")
    yield "en", K("secretKeyRef: {name: db-credentials, key: password}")
    yield "en", K("SELECT id, email, password_hash FROM users WHERE last_login > now() - interval '30 days';")
    yield "en", K("npm install @types/node@20.11.5 typescript@5.4.2")
    yield "en", K("git clone git@github.com:torvalds/linux.git")
    yield "en", K("password=$1; token=\"$TOKEN\"")


def safe_numbers(v):
    yield "en", K("2024-06-01T10:15:30.123456Z level=info duration=00:01:30")
    yield "en", K("timestamps 1718812345 and 1718812345678 are in UTC")
    yield "en", K(f"order total: 3 items, page 12 of 48, port 8443, exit code 137")
    yield "fr", K("La version 3.11.4 corrige 12 failles, soit 35 % de moins qu'en 2023.")
    yield "en", K("memory 0x7ffee4b2c9a8 rsp=0x00007f3a1c2d")
    yield "en", K("latency p50=12.4ms p99=220.13ms over 1,250,000 requests")
    yield "en", K("ISBN, RFC 7231, CVE-2024-3094 and ISO 27001 are references")


def safe_prose(v):
    yield "fr", K("Le mot de passe doit contenir au moins douze caractères et ne jamais être partagé.")
    yield "fr", K("le mot de passe est expiré, merci de le réinitialiser")
    yield "en", K("The password is required and must be at least 12 characters long.")
    yield "en", K("your token is invalid or has expired")
    yield "fr", K("Le service redémarre toutes les dix minutes depuis la mise à jour du noyau.")
    yield "en", K("The scheduler assigns each pod to a node based on resource requests and affinity rules.")
    yield "en", K("A pull request should be small, tested and easy to review.")
    yield "fr", K("La marine nationale a commandé une pierre blanche et une rose pâle.")
    yield "en", K("Kubernetes, Docker and PostgreSQL are used in production.")
    yield "fr", K("Configurer le client, vérifier le contact électrique, puis relancer la commande.")
    yield "en", K("Use the API key from the dashboard, then set the secret name in the manifest.")
    yield "en", K("Rotate credentials every 90 days; never commit secrets.")


def safe_config(v):
    yield "en", K("user: node\nworkdir: /app\ntoken_type: bearer\npassword_min_length: 12")
    yield "en", K("services:\n  web:\n    image: nginx:1.27\n    ports:\n      - \"8080:80\"")
    yield "en", K("[tool.pytest.ini_options]\naddopts = \"-q\"\ntestpaths = [\"tests\"]")
    yield "en", K("location /api/ { proxy_pass http://backend:8000; proxy_set_header Host $host; }")
    yield "en", K("{\"name\": \"left-pad\", \"version\": \"1.3.0\", \"license\": \"MIT\"}")
    yield "en", K("resource \"aws_instance\" \"web\" { instance_type = \"t3.micro\" }")
    yield "en", K("id;label;quantity\n12;screws;400\n13;bolts;250")


def reported_leaks(v):
    """The leaks measured on the first engine, kept as they were reported."""
    yield "en", f"DB_PASSWORD={S(v.password())}"
    yield "en", f"db_password: {S(v.password())}"
    yield "en", f"{{\"user\": \"app\", \"password\": \"{S(v.password())}\"}}"
    yield "fr", f"mot_de_passe={S(v.password_plain() + '!' + v.chars(4))}"
    yield "fr", f"Le mot de passe du serveur est {S(v.password())} {K('et il faut le changer')}"
    yield "en", f"mysql -h localhost -u root -p{S(v.password())} {K('shop')}"
    yield "en", f"Authorization: Basic {S(b64(v.login() + ':' + v.password()))}"
    yield "fr", f"née le {S(v.date())}, {K('dossier complet')}"
    iban = v.iban_fr()
    yield "fr", f"{K('Virement')} {S(iban[:14])}\n{S(iban[14:].strip())}"
    address = v.ip()
    yield "en", f"{K('connection from')} {S(address[:3] + chr(0x200B) + address[3:])}"
    yield "en", f"write to {S(v.login() + ' at ' + v.word() + ' dot com')}"
    yield "fr", f"{K('Dossier de')} {S(v.name().upper())}"
    yield "en", f"GET /invite?email={S(quote(v.email(), safe=''))}&{K('lang=en')}"
    yield "en", f"CPR {S(v.cpr_dk())}"
    yield "fr", f"rappeler {S(v.name().lower())} {K('avant midi')}"
    yield "en", f"first_name,last_name,plan\n{S(v.first())},{S(v.last())},{K('gold')}"
    yield "en", f"{K('The invoice was approved by')} {S(v.name())} {K('yesterday')}"


CATEGORIES = [
    reported_leaks,
    env_files, yaml_files, json_files, toml_hcl_ini_xml, cli_flags, connection_strings, http_headers,
    provider_tokens, private_keys, secrets_in_prose, secrets_in_code, encoded_values, invisible_and_lookalike,
    split_over_lines, names_fr, names_en, keyed_identity, dates_of_birth, phones, postal_addresses, financial,
    national_ids, network, tabular, logs_and_traces, tickets, safe_identifiers, safe_code, safe_numbers, safe_prose,
    safe_config,
]
