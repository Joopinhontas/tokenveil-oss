"""Training passages with known labels: structured text, chat and technical talk.

The wording is deliberately different from ../selection/corpus.py, which only
measures. Names come from the labelled web text, plus an international list.
"""

import random
import re

FIRST = """Adaeze Adil Agnieszka Aisha Alejandra Alfonso Amadou Amina Anastasia Andrzej Anh Arjun Ashwin Astrid Ayşe Babajide
Bahar Beatriz Bogdan Bronisława Camilo Cheikh Chloé Daichi Damilola Darius Deepa Devi Dieudonné Dimitra Ebru Efua Ekaterina Elif
Emeka Enrique Esra Farah Faiza Fatima Ferhat Fumiko Giorgos Gustavo Habiba Hamid Haruto Hasan Henrik Hiroko Ibrahim Ifeanyi Ilse
Inés Ioana Irena Isabela Ivana Jarosław Jiho Joaquín Kaito Kamal Karolina Kateryna Keiko Khalid Kofi Kwame Lakshmi Lars Leila
Linh Luca Magda Mamadou Manoj Marek Marisol Mehmet Meera Mikael Milica Minh Moussa Nadia Naoko Neha Ngozi Niamh Nikolaos Noor
Oksana Olumide Oumar Padma Paolo Paweł Pilar Rajesh Rania Rashid Renata Rodrigo Saanvi Salma Samir Sanjay Sekou Seo-yeon Sergei
Shreya Sunita Tanvi Tariq Tatiana Tomasz Uchenna Vikram Viktor Wanjiru Xavier Yasmin Yuki Yusuf Zainab Zoltán Aaron Alice Amy
Andrew Anna Anne Arthur Ben Benoît Caroline Catherine Chantal Charles Claire Daniel David Emma Eric Florence François Frank
George Hélène Henri Isabelle Jack James Jean Joël John Julie Karen Kevin Laura Laurent Louis Lucie Marc Marie Mark Martin
Matthieu Michel Nathalie Nicolas Olivier Pascal Patrick Paul Philippe Pierre Rachel Robert Sandra Sarah Simon Sophie Stéphane
Susan Sylvie Thomas Tom Valérie Vincent William Zoé""".split()
LAST = """Abara Abdi Achebe Aguilar Ahmed Almeida Amrani Andersen Arslan Asante Aziz Bâ Bakker Balogun Banerjee Barzani Bauer
Belkacem Benali Berg Bianchi Boateng Bogdanov Bondarenko Bouzid Campos Castillo Çelik Chatterjee Chen Cissé Costa Coulibaly
Dąbrowski Das Demir Deshpande Diop Dlamini Dubois Eriksson Esposito Farouk Fernández Fischer Fofana Fujimoto García Georgiou
Ghosh Gomes Gupta Haddad Hansen Hashimoto Hernández Hoang Horvat Hussain Ivanov Iyer Jankowski Johansson Kamara Kapoor Kaya
Keita Khan Kim Kowalski Kumar Lam Larsen Lê Lindqvist Liu Lombardi Mahmoud Mansouri Marin Mendes Mensah Meyer Mishra Moreau
Mwangi Nair Nakamura Navarro Ndiaye Nielsen Novák Obi Öztürk Papadopoulos Patel Pereira Petrov Pham Popescu Qureshi Rahman
Ramírez Reddy Ricci Rossi Saïdi Sato Schneider Sharma Shevchenko Silva Singh Suzuki Tadić Tanaka Touré Tran Usman Vargas Vega
Virtanen Wang Weber Yamada Yılmaz Zhou Ziani Adams Bernard Bertrand Brown Carter Clarke Collins Cooper David Durand Edwards
Evans Faure Fournier Girard Green Harris Hill Hughes Jackson Jones Laurent Lambert Lefebvre Lewis Martin Mercier Michel Moore
Morris Nicolas Perrin Phillips Richard Robert Robinson Roux Simon Smith Taylor Thomas Thompson Turner Walker White Wilson Wood
d'Almeida de la Cruz|van der Berg|Le Gall|O'Connor|McAllister|Ben Salah""".replace("\n", " ")
LAST = [w for part in LAST.split("|") for w in ([part] if part.count(" ") < 4 and part[0].isupper() and "Cruz" not in part else part.split()) if w not in ("de", "la")]
PLACES = """Paris Marseille Toulouse Nantes Strasbourg Bordeaux Lille Rennes Reims Grenoble Dijon Angers Nîmes Brest Limoges
Amiens Metz Perpignan Orléans Mulhouse Rouen Caen Nancy Avignon Pau Cannes Antibes Valence Chambéry Lorient Genève Bruxelles
Montréal London Manchester Bristol Cardiff Dublin Edinburgh Glasgow Boston Chicago Denver Seattle Dallas Atlanta Houston Phoenix
Detroit Portland Austin Toronto Vancouver Berlin Munich Madrid Barcelona Lisbon Porto Milan Naples Warsaw Prague Vienna Oslo
Nairobi Lagos Dakar Abidjan Tunis Casablanca Cairo Istanbul Mumbai Tokyo Osaka Seoul Singapore Sydney France Belgique Germany
Spain Portugal Morocco Senegal Canada Bretagne Normandie Occitanie Ohio Texas Colorado""".split()
ORG_A = """Alva Bori Cala Delph Eno Fira Glan Helio Ister Jova Kora Luma Mira Nexa Orbi Pola Quanta Riva Sola Terra Ultra Veri
Wexa Xylo Zeph Aero Bio Cyber Data Electro Geo Hydro Inno Medi Opti Phyto Agro""".split()
ORG_B = "lis nova tech dis ria mont via gen corp line sys met dyn tis val ron care soft pharma data".split()
ORG_SUFFIX = ["", "", "", " SAS", " SARL", " SA", " Ltd", " Inc", " Inc.", " GmbH", " LLC", " Group", " Partners", " Consulting",
              " Industries", " Logistics", " Systems", " & Co", " Conseil", " et Fils", " Services", " Solutions"]
ORG_PREFIX = ["", "", "", "", "Groupe ", "Société ", "Cabinet ", "Banque ", "Mutuelle ", "Clinique ", "Université de ", "Ateliers "]
TECH = """Kubernetes Docker PostgreSQL MySQL Redis Grafana Prometheus Terraform Ansible Jenkins GitLab GitHub Nginx Apache Traefik
Kafka RabbitMQ Elasticsearch Kibana MongoDB SQLite Python Rust TypeScript JavaScript React Svelte Vue Angular Django Flask FastAPI
Spring Laravel Symfony Webpack Vite Node npm Cargo Maven Gradle Helm Istio Vault Consul Keycloak OAuth LDAP SAML JWT TLS DNS DHCP
SSH Linux Ubuntu Debian Alpine Windows macOS Android iOS AWS Azure GCP Lambda S3 EC2 CloudFront Cloudflare Ceph MinIO Loki Promtail
Wireguard Proxmox Ollama PyTorch TensorFlow NumPy Pandas Jupyter Airflow Spark Hadoop Snowflake BigQuery dbt Celery Gunicorn
Uvicorn Tokio Axum Serde Rustls OpenSSL GraphQL gRPC Protobuf Swagger OpenAPI Postman ESLint Prettier Jest Pytest Cypress
Playwright Selenium Sentry Datadog Splunk Zabbix Nagios Bash PowerShell Vim VSCode Excel Word Outlook Teams Slack Jira Confluence
Notion Claude ChatGPT Gemini Copilot API REST JSON YAML TOML CSV XML HTML CSS SQL CRUD CPU GPU RAM SSD VPN CDN CI CD SDK CLI""".split()

# {P} person, {F} first name, {L} last name, {O} organisation, {C} place,
# {T} technology (never sensitive), {N} number, {W} lowercase word.
TEMPLATES = r"""
{P};{P};{O};{C};{N}
"{P}","{O}","{C}",{N}
{N},{F},{L},{C},{W}
{N}\t{P}\t{O}\t{W}
{"id": {N}, "fullName": "{P}", "employer": "{O}", "town": "{C}", "enabled": false}
{"user": {"first": "{F}", "last": "{L}"}, "status": "{W}"}
{"service": "{W}", "backend": "{T}", "replicas": {N}}
owner: {P}\nteam: {W}\nstack: {T}\nregion: {W}
contact:\n  name: {P}\n  company: {O}\n  location: {C}
service: {W}\nimage: {W}:{N}\nport: {N}
commit {N}\nAuthor: {P}\nDate: {N}\n\n    fix {W} in {T} client
Signed-off-by: {P}
Reviewed-by: {P} ({O})
/* written by {P} for {O} */
# maintainer {P}, see {T} docs
// {F} said this breaks with {T} {N}
// FIXME({F}): handle {W} properly
UPDATE users SET full_name = '{P}', city = '{C}' WHERE id = {N};
SELECT * FROM {W} WHERE owner = '{P}' AND company = '{O}' LIMIT {N};
SELECT {W}, {W} FROM {W} WHERE {W} = {N};
<customer><name>{P}</name><company>{O}</company><city>{C}</city></customer>
user = User(name="{P}", company="{O}", city="{C}")
logger.info("{W} {W} for {P}")
assert greet("{F}") == "hello {F}"
{N}-{N}-{N} {N}:{N}:{N} ERROR [{W}] order {N} rejected, buyer {P}, site {C}
{N}:{N}:{N} {W}[{N}]: session opened by {P}
INFO {W} user="{P}" org="{O}" action={W} duration={N}ms
DEBUG {T} connection pool size {N}, {W} {W}
WARN {T} {W} timeout after {N}ms, retrying
[{N}] {W}: cannot reach {T} on port {N}
Ticket #{N} | Demandeur : {P} | Site : {C} | Statut : {W}
Ticket #{N} | Requester: {P} | Office: {C} | Status: {W}
Nom du patient : {P}\nMédecin : Dr {L}\nÉtablissement : {O}
Patient name: {P}\nPhysician: Dr {L}\nFacility: {O}
Client : {O}\nInterlocuteur : {P}\nVille : {C}
Customer: {O}\nContact person: {P}\nCity: {C}
Salarié : {L} {F}\nPoste : technicien\nSite : {C}
Employee: {L}, {F}\nRole: technician\nSite: {C}
{L} {F}, {C}
{L}, {F}
Mme {L} a validé la commande de {O}.
M. {L} et Mme {L} arrivent à {C} lundi.
Mr {L} approved the order from {O}.
Mrs {L} and Mr {L} arrive in {C} on Monday.
Bonjour {F}, as-tu pu regarder le problème {T} ?
Coucou {F}, on se voit à {C} ?
Hi {F}, did you get a chance to look at the {T} issue?
Thanks {F}! See you in {C}.
Merci {F}, je transmets à {P}.
Demande à {F} de redémarrer {T} sur la machine de {W}.
Ask {F} to restart {T} on the {W} box.
{P} de chez {O} nous a envoyé le contrat, résume-le en trois points.
{P} from {O} sent us the contract, summarise it in three points.
Écris un message de félicitations pour {P} qui rejoint {O}.
Write a congratulation note for {P} who joins {O}.
Mon fils {F} a de la fièvre depuis hier, que faire ?
My daughter {F} has had a fever since yesterday, what should I do?
Je cherche un plombier à {C}, {P} m'a conseillé {O}.
I need a plumber in {C}, {P} recommended {O}.
Le bail est au nom de {P}, le garant est {P}.
The lease is under the name of {P}, the guarantor is {P}.
Compte rendu : présents {P}, {P} et {P}, excusé {P}.
Minutes: attending {P}, {P} and {P}, apologies from {P}.
Traduis ce paragraphe en anglais et corrige les fautes.
Translate this paragraph and fix the grammar.
Comment installer {T} avec {T} sur {T} ?
How do I install {T} with {T} on {T}?
Pourquoi {T} renvoie une erreur {N} quand {T} redémarre ?
Why does {T} return error {N} when {T} restarts?
Compare {T} et {T} pour un petit projet.
Compare {T} and {T} for a small project.
{T} et {T} communiquent par {T}, le port {N} est ouvert.
Upgrade {T} from {N} to {N}, then rebuild the {T} image.
Mets à jour {T} puis relance les tests {T}.
Je veux migrer de {T} vers {T} sans interruption.
Ajoute un bouton Enregistrer et un menu Paramètres dans la page Tableau de bord.
Add a Save button and a Settings menu to the Dashboard page.
La facture, le devis et le bon de commande sont dans le dossier Documents.
The invoice, the quote and the purchase order are in the Documents folder.
Error: {W} is not defined\n    at {W} ({W}.js:{N}:{N})
npm WARN deprecated {W}@{N}: use {W} instead
import {W} from '{W}';\nimport { {W} } from './{W}';
fn {W}(value: &str) -> Option<{N}> { None }
Nouveau contrat {O} : budget validé, démarrage à {C}.
New {O} contract: budget approved, kick-off in {C}.
Conseil d'administration de {O}, {C}
NOM {L} PRENOM {F} NE A {C}
LASTNAME {L} FIRSTNAME {F} BORN IN {C}
CONTRAT ENTRE {O} ET {P}
AGREEMENT BETWEEN {O} AND {P}
VEUILLEZ CONTACTER {P} AU SIÈGE DE {O}
PLEASE CONTACT {P} AT THE {O} OFFICE
ATTENTION : NE PAS ÉTEINDRE LE SERVEUR {T}
WARNING: DO NOT POWER OFF THE {T} SERVER
ERREUR CRITIQUE : ESPACE DISQUE INSUFFISANT
CONFIRMATION DE COMMANDE ET CONDITIONS GÉNÉRALES DE VENTE
"""
TEMPLATES = [t.replace("\\n", "\n").replace("\\t", "\t") for t in TEMPLATES.strip().split("\n")]
WORDS = """active pending closed orders invoices worker billing account update sync config import export token cache queue payload
parser handler builder request response session storage index schema migration backup cluster node gateway proxy router controller
service module package library test fixture client server database table column record field value status error""".split()
SLOT = re.compile(r"\{([PFLOCTNW])\}")
KIND = {"P": 0, "F": 0, "L": 0, "O": 1, "C": 2}


class Synth:
    def __init__(self, people, orgs, places):
        """Lists harvested from the labelled web text."""
        self.people, self.orgs, self.places = people, orgs, places

    def person(self, rng):
        if self.people and rng.random() < 0.4:
            return rng.choice(self.people)
        name = f"{rng.choice(FIRST)} {rng.choice(LAST)}"
        r = rng.random()
        if r < 0.04:
            return f"{rng.choice(FIRST)}-{name}"
        if r < 0.08:
            return f"{name}-{rng.choice(LAST)}"
        return name

    def org(self, rng):
        if self.orgs and rng.random() < 0.5:
            return rng.choice(self.orgs)
        if rng.random() < 0.15:
            return f"{rng.choice(LAST)} & {rng.choice(LAST)}"
        return rng.choice(ORG_PREFIX) + rng.choice(ORG_A) + rng.choice(ORG_B) + rng.choice(ORG_SUFFIX)

    def passage(self, rng):
        """One to four templates: (text, [(start, end, kind)])."""
        text, spans = "", []
        for template in rng.choices(TEMPLATES, k=rng.choice((1, 1, 2, 3, 4))):
            cursor = 0
            if text:
                text += "\n"
            for m in SLOT.finditer(template):
                text += template[cursor:m.start()]
                value = self.value(rng, m[1])
                if m[1] in KIND:
                    spans.append((len(text), len(text) + len(value), KIND[m[1]]))
                text += value
                cursor = m.end()
            text += template[cursor:]
        return text, spans

    def value(self, rng, slot):
        if slot == "P":
            return self.person(rng)
        if slot == "F":
            return rng.choice(FIRST)
        if slot == "L":
            return rng.choice(LAST)
        if slot == "O":
            return self.org(rng)
        if slot == "C":
            return rng.choice(self.places) if self.places and rng.random() < 0.4 else rng.choice(PLACES)
        if slot == "T":
            return rng.choice(TECH)
        if slot == "N":
            return str(rng.randrange(1, 10 ** rng.randint(1, 5)))
        return rng.choice(WORDS)


if __name__ == "__main__":
    demo = Synth([], [], [])
    source = random.Random(1)
    for _ in range(12):
        sample, marks = demo.passage(source)
        print(sample, [sample[a:b] for a, b, _ in marks], "\n--")
