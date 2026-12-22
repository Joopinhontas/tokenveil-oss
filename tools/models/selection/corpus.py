"""Generate the corpus used to choose the NER model (names, organisations, places).

Every person, company and address is invented by combining word lists. Output is
JSON Lines: {id, category, lang, split, text, sensitive, safe}. `sensitive` lists
every sensitive value in the text, so anything else that gets masked counts as
over-redaction. Templates, not only fillers, are split between `dev` (may be used
to tune decoding) and `test` (only measured).

Usage: python3 corpus.py > ner.jsonl
"""

import json
import random
import re
import sys

FIRST_FR = "Margaux Théo Élodie Baptiste Solène Corentin Maëlys Gaspard Ophélie Thibault Anaïs Loïc Capucine Rémi Noémie Aurélien Clémence Yann Bérengère Jean-Marc Marie-Laure Hugo Pierrick Séverine Gaëtan".split()
LAST_FR = "Lebrun Delacroix Marchand Petit Rousseau Garnier Le Goff|Le Goff|Chevallier Vasseur Boulanger Fontaine Lemaire de Villiers|de Villiers|Berthelot Quéméneur Roche Leroy Pasquier Guérin Charpentier Boucher Morel Castellan Haudecoeur"
LAST_FR = [w for w in re.findall(r"\|([^|]+)\||(\S+)", LAST_FR)]
LAST_FR = [a or b for a, b in LAST_FR if (a or b) not in ("Le", "Goff", "de", "Villiers")]
FIRST_EN = "Harriet Oliver Megan Declan Abigail Trevor Sienna Callum Brooke Desmond Imogen Wesley Tabitha Grant Hazel Dexter Paige Rowan Fiona Curtis".split()
LAST_EN = "Whitfield Ashworth Pemberton Hargreaves Baker Sinclair Donnelly O'Rourke Fairbanks Holloway Mercer Underwood Blackwood Young Stone Kirkpatrick Caldwell Price Winslow Marsh".split()
FIRST_INT = "Oluwaseun Nguyễn Priyanka Khadija Zbigniew Siobhán Ximena Takumi Aigerim Chidinma Gülşen Mihai Anneliese Youssef Fatoumata Hyun-woo Ravi Dragana Søren Thandiwe Wei Amara Ismaël Jorge Svetlana".split()
LAST_INT = ["Adeyemi", "Thị Hoa", "Raghunathan", "El Khoury", "Wójcik", "Ní Bhriain", "Villaseñor", "Kobayashi", "Nurlanova", "Okonkwo", "Yıldırım", "Ionescu", "Grünewald", "Benchekroun", "Diallo", "Park", "Subramanian", "Kovačević", "Østergaard", "Nkosi", "Zhang", "Mbeki", "Traoré", "Cárdenas", "Morozova"]
ORG_FR = ["Verdalis", "Atelier Morvan", "Groupe Solendis", "Banque Aurélienne", "Mutuelle des Trois Vallées", "Transports Kerbrat", "Clinique Saint-Aubin", "Laboratoires Novexia", "Maison Perrache", "Crédit Boréal", "Cabinet Lormeau et Associés", "Société Nordalim", "Imprimerie Castelnau", "Assurances Meridiane"]
ORG_EN = ["Brightwell Holdings", "Kestrel Robotics", "Harbourline Insurance", "Northgate Freight", "Oakridge Medical Group", "Stellarix Inc", "Pinecrest Capital", "Copperfield & Sons", "Larkspur Analytics", "Redmoor Energy", "Tidewater Logistics Ltd", "Fernhill University Hospital"]
PLACE_FR = ["Lyon", "Saint-Étienne", "Quimper", "Villeurbanne", "Aix-en-Provence", "La Rochelle", "Clermont-Ferrand", "Besançon", "Tourcoing", "Bayonne", "Annecy", "Le Havre", "Montauban", "Colmar"]
PLACE_EN = ["Leeds", "Pittsburgh", "Tucson", "Inverness", "Milwaukee", "Aberdeen", "Sacramento", "Norwich", "Boise", "Swansea", "Tulsa", "Galway", "Halifax", "Wellington"]

# (category, template, [safe fragments]). {P} person, {F} first name, {L} last
# name, {O} organisation, {C} place; a digit after the letter makes a second one.
FR = [
    ("prose", "Bonjour, je m'appelle {P} et j'habite à {C} depuis trois ans.", ["Bonjour", "depuis trois ans"]),
    ("prose", "Le contrat a été signé hier par {P}, directrice financière de {O}.", ["Le contrat a été signé hier par", "directrice financière"]),
    ("prose", "{F} a appelé ce matin, il faut la rappeler avant midi.", ["a appelé ce matin", "rappeler avant midi"]),
    ("prose", "Peux-tu reformuler ce message pour {P} ? Le client {O} attend une réponse.", ["Peux-tu reformuler ce message", "attend une réponse"]),
    ("prose", "Nous avons rencontré l'équipe de {O} à {C} la semaine dernière.", ["Nous avons rencontré", "la semaine dernière"]),
    ("prose", "La réunion avec {P} et {P2} est reportée à mardi.", ["La réunion avec", "est reportée à mardi"]),
    ("prose", "Selon {L}, la migration de la base PostgreSQL prendra deux jours.", ["la migration de la base PostgreSQL prendra deux jours"]),
    ("prose", "Le dossier médical de {P}, suivi à {C}, mentionne une allergie à la pénicilline.", ["Le dossier médical de", "mentionne une allergie"]),
    ("prose", "Ma voisine {F} travaille chez {O}.", ["Ma voisine", "travaille chez"]),
    ("prose", "Rédige une lettre de licenciement pour {P}, salarié de {O} depuis 2019.", ["Rédige une lettre de licenciement pour", "salarié de"]),
    ("prose", "Le litige oppose {O} à {O2} devant le tribunal de {C}.", ["Le litige oppose", "devant le tribunal"]),
    ("prose", "Docteur {L} a prescrit un traitement de dix jours.", ["a prescrit un traitement de dix jours"]),
    ("prose", "J'ai croisé {P} à la gare de {C}, il partait pour {C2}.", ["J'ai croisé", "il partait pour"]),
    ("prose", "{L} {F}, né en 1984, réside à {C}.", ["né en 1984", "réside à"]),
    ("email", "De : {P}\nÀ : {P2}\nObjet : Relance facture\n\nBonjour {F},\n\nMerci de régler la facture avant vendredi.\n\nCordialement,\n{P}\n{O}", ["Objet : Relance facture", "Merci de régler la facture avant vendredi", "Cordialement"]),
    ("email", "Bonjour {F},\n\nJe te confirme le rendez-vous de jeudi avec {P} dans les locaux de {O}.\n\nBien à toi,\n{F2}", ["Je te confirme le rendez-vous de jeudi", "Bien à toi"]),
    ("email", "Salut,\nla livraison pour {O} part de {C} demain.\n{P}", ["la livraison pour", "demain"]),
    ("email", "Madame {L},\n\nSuite à notre échange, veuillez trouver ci-joint le devis.\n\n{P}\nResponsable commercial, {O}", ["Suite à notre échange, veuillez trouver ci-joint le devis", "Responsable commercial"]),
    ("log", "2026-03-12 08:14:02 INFO AuthService - Connexion réussie pour {P} depuis le poste comptabilité", ["INFO AuthService", "Connexion réussie pour", "depuis le poste comptabilité"]),
    ("log", "[ERROR] BillingHandler: impossible de facturer le client {O} (code 402)", ["[ERROR] BillingHandler", "impossible de facturer le client", "(code 402)"]),
    ("log", "WARN  ticket 88213 assigné à {P}, priorité haute", ["WARN", "assigné à", "priorité haute"]),
    ("log", "08:22:41 crm-sync: fiche {O} / contact {P} mise à jour", ["08:22:41 crm-sync: fiche", "contact", "mise à jour"]),
    ("csv", "nom;prenom;ville;statut\n{L};{F};{C};actif\n{L2};{F2};{C2};inactif", ["nom;prenom;ville;statut", "actif", "inactif"]),
    ("csv", "id,client,societe,montant\n1,{P},{O},ok\n2,{P2},{O2},ko", ["id,client,societe,montant"]),
    ("code", "# Auteur : {P}\ndef calcul_tva(montant):\n    return montant * 0.2\n", ["def calcul_tva(montant):", "return montant * 0.2", "# Auteur"]),
    ("code", "const client = { nom: \"{P}\", ville: \"{C}\", actif: true };", ["const client", "nom:", "ville:", "actif: true"]),
    ("code", "INSERT INTO clients (nom, societe) VALUES ('{P}', '{O}');", ["INSERT INTO clients (nom, societe) VALUES"]),
    ("code", "// TODO demander à {F} si la fonction renderInvoice gère les avoirs", ["// TODO demander à", "si la fonction renderInvoice gère les avoirs"]),
    ("lower", "salut, tu peux relancer {P} chez {O} stp ?", ["salut, tu peux relancer", "stp"]),
    ("lower", "je m'appelle {P} et j'habite à {C}", ["je m'appelle", "et j'habite à"]),
    ("lower", "rdv demain avec {P} pour parler du budget", ["rdv demain avec", "pour parler du budget"]),
    ("lower", "{F} et {F2} sont absents cette semaine", ["sont absents cette semaine"]),
    ("lower", "peux-tu écrire un mail à {P} pour s'excuser du retard", ["peux-tu écrire un mail à", "pour s'excuser du retard"]),
    ("upper", "ATTESTATION DE TRAVAIL : {P} EST EMPLOYÉ PAR {O} À {C}", ["ATTESTATION DE TRAVAIL", "EST EMPLOYÉ PAR"]),
    ("upper", "NOM : {L}\nPRÉNOM : {F}\nVILLE : {C}", ["NOM", "PRÉNOM", "VILLE"]),
    ("upper", "URGENT : APPELER {P} AVANT 18H", ["URGENT", "APPELER", "AVANT 18H"]),
    ("upper", "LE CLIENT {P} DEMANDE LE REMBOURSEMENT DE SA COMMANDE", ["LE CLIENT", "DEMANDE LE REMBOURSEMENT DE SA COMMANDE"]),
]
EN = [
    ("prose", "Hi, my name is {P} and I live in {C}.", ["Hi, my name is", "and I live in"]),
    ("prose", "The lease was signed yesterday by {P}, operations manager at {O}.", ["The lease was signed yesterday by", "operations manager"]),
    ("prose", "{F} called this morning and wants a refund.", ["called this morning and wants a refund"]),
    ("prose", "Please rewrite this paragraph for {P}; {O} is waiting for an answer.", ["Please rewrite this paragraph for", "is waiting for an answer"]),
    ("prose", "We visited the {O} warehouse in {C} last week.", ["We visited the", "warehouse in", "last week"]),
    ("prose", "The meeting with {P} and {P2} has been moved to Tuesday.", ["The meeting with", "has been moved to"]),
    ("prose", "According to {L}, the Kubernetes migration will take two sprints.", ["the Kubernetes migration will take two sprints"]),
    ("prose", "Patient {P}, treated in {C}, reports chest pain since Monday.", ["treated in", "reports chest pain since"]),
    ("prose", "My neighbour {F} works for {O}.", ["My neighbour", "works for"]),
    ("prose", "Draft a termination letter for {P}, employed by {O} since 2019.", ["Draft a termination letter for", "employed by"]),
    ("prose", "{O} is suing {O2} in a {C} court over unpaid invoices.", ["is suing", "court over unpaid invoices"]),
    ("prose", "Dr. {L} prescribed ten days of antibiotics.", ["prescribed ten days of antibiotics"]),
    ("prose", "I met {P} at the {C} airport on her way to {C2}.", ["I met", "airport on her way to"]),
    ("prose", "The applicant, {P}, has resided in {C} since 2011.", ["The applicant", "has resided in"]),
    ("email", "From: {P}\nTo: {P2}\nSubject: Overdue invoice\n\nHi {F},\n\nPlease settle the invoice by Friday.\n\nRegards,\n{P}\n{O}", ["Subject: Overdue invoice", "Please settle the invoice by", "Regards"]),
    ("email", "Hi {F},\n\nConfirming Thursday's meeting with {P} at the {O} office.\n\nCheers,\n{F2}", ["meeting with", "Cheers"]),
    ("email", "Hello,\nthe shipment for {O} leaves {C} tomorrow.\n{P}", ["the shipment for", "tomorrow"]),
    ("email", "Dear Ms {L},\n\nPlease find the quote attached.\n\n{P}\nAccount manager, {O}", ["Please find the quote attached", "Account manager"]),
    ("log", "2026-03-12 08:14:02 INFO AuthService - Login succeeded for {P} from workstation 12", ["INFO AuthService", "Login succeeded for", "from workstation 12"]),
    ("log", "[ERROR] BillingHandler: cannot charge customer {O} (code 402)", ["[ERROR] BillingHandler", "cannot charge customer", "(code 402)"]),
    ("log", "WARN  ticket 88213 assigned to {P}, priority high", ["WARN", "assigned to", "priority high"]),
    ("log", "08:22:41 crm-sync: account {O} / contact {P} updated", ["08:22:41 crm-sync: account", "contact", "updated"]),
    ("csv", "last_name;first_name;city;status\n{L};{F};{C};active\n{L2};{F2};{C2};inactive", ["last_name;first_name;city;status", "active", "inactive"]),
    ("csv", "id,customer,company,result\n1,{P},{O},ok\n2,{P2},{O2},ko", ["id,customer,company,result"]),
    ("code", "# Author: {P}\ndef compute_vat(amount):\n    return amount * 0.2\n", ["def compute_vat(amount):", "return amount * 0.2", "# Author"]),
    ("code", "const customer = { name: \"{P}\", city: \"{C}\", active: true };", ["const customer", "name:", "city:", "active: true"]),
    ("code", "INSERT INTO customers (name, company) VALUES ('{P}', '{O}');", ["INSERT INTO customers (name, company) VALUES"]),
    ("code", "// TODO ask {F} whether renderInvoice handles credit notes", ["// TODO ask", "whether renderInvoice handles credit notes"]),
    ("lower", "hey, can you ping {P} at {O} please", ["hey, can you ping", "please"]),
    ("lower", "my name is {P} and i live in {C}", ["my name is", "and i live in"]),
    ("lower", "meeting tomorrow with {P} about the budget", ["meeting tomorrow with", "about the budget"]),
    ("lower", "{F} and {F2} are off this week", ["are off this week"]),
    ("lower", "can you write an email to {P} to apologise for the delay", ["can you write an email to", "to apologise for the delay"]),
    ("upper", "EMPLOYMENT CERTIFICATE: {P} IS EMPLOYED BY {O} IN {C}", ["EMPLOYMENT CERTIFICATE", "IS EMPLOYED BY"]),
    ("upper", "LAST NAME: {L}\nFIRST NAME: {F}\nCITY: {C}", ["LAST NAME", "FIRST NAME", "CITY"]),
    ("upper", "URGENT: CALL {P} BEFORE 6 PM", ["URGENT", "CALL", "BEFORE 6 PM"]),
    ("upper", "CUSTOMER {P} REQUESTS A REFUND FOR THE ORDER", ["CUSTOMER", "REQUESTS A REFUND FOR THE ORDER"]),
]
# Nothing sensitive at all: the whole text must survive.
CLEAN = [
    ("fr", "Comment configurer un Ingress NGINX avec cert-manager sur Kubernetes ?"),
    ("fr", "La requête SQL fait un full scan, il manque un index sur la colonne status."),
    ("fr", "Explique la différence entre un Deployment et un StatefulSet."),
    ("fr", "Corrige ce test : la fonction parseConfig renvoie null quand le fichier YAML est vide."),
    ("fr", "Terraform signale un cycle entre les modules réseau et calcul."),
    ("fr", "Le pod redémarre en boucle avec l'erreur CrashLoopBackOff, voici le Dockerfile."),
    ("fr", "Ajoute une option --dry-run au script de déploiement Ansible."),
    ("fr", "Le build Webpack échoue depuis la mise à jour de TypeScript et d'ESLint."),
    ("fr", "Écris une fonction Python qui trie une liste de dictionnaires par date."),
    ("fr", "Le cache Redis expire trop tôt, augmente le TTL dans la configuration."),
    ("fr", "Merci, ça marche ! Peux-tu maintenant ajouter des tests unitaires ?"),
    ("fr", "Grafana n'affiche plus les métriques Prometheus depuis ce matin."),
    ("en", "How do I configure an NGINX Ingress with cert-manager on Kubernetes?"),
    ("en", "The SQL query does a full scan, an index is missing on the status column."),
    ("en", "Explain the difference between a Deployment and a StatefulSet."),
    ("en", "Fix this test: parseConfig returns null when the YAML file is empty."),
    ("en", "Terraform reports a cycle between the network and compute modules."),
    ("en", "The pod keeps restarting with CrashLoopBackOff, here is the Dockerfile."),
    ("en", "Add a --dry-run option to the Ansible deployment script."),
    ("en", "The Webpack build fails since the TypeScript and ESLint upgrade."),
    ("en", "Write a Python function that sorts a list of dictionaries by date."),
    ("en", "The Redis cache expires too early, raise the TTL in the configuration."),
    ("en", "Thanks, it works! Can you add unit tests now?"),
    ("en", "Grafana stopped showing Prometheus metrics this morning."),
    ("en", "systemd[1]: nginx.service: Scheduled restart job, restart counter is at 12."),
    ("en", "kernel: Out of memory: Killed process 4121 (java) total-vm:8123456kB"),
    ("en", "Mar 12 08:14:02 INFO  Starting Flyway migration, schema version 42"),
    ("en", "pub async fn handle(State(state): State<AppState>) -> Result<Json<Value>, Error> {"),
    ("en", "import { useState, useEffect } from 'react';\nexport default function Dashboard() {}"),
    ("en", "class InvoiceRepository(BaseRepository):\n    def find_by_status(self, status: str):\n        pass"),
    ("en", "resource \"aws_s3_bucket\" \"logs\" {\n  acl = \"private\"\n}"),
    ("en", "FROM node:20-alpine\nWORKDIR /app\nCOPY package.json .\nRUN npm ci"),
    ("en", "error[E0382]: borrow of moved value: `config`\n  --> src/main.rs:42:18"),
    ("en", "Traceback (most recent call last):\n  File \"app.py\", line 12, in <module>\nKeyError: 'status'"),
    ("en", "git rebase --onto main feature/login feature/billing"),
    ("en", "SELECT COUNT(*) FROM orders WHERE created_at > NOW() - INTERVAL '7 days' GROUP BY status;"),
]


def fill(rng, template, lang, foreign):
    first, last = (FIRST_FR, LAST_FR) if lang == "fr" else (FIRST_EN, LAST_EN)
    if foreign:
        first, last = FIRST_INT, LAST_INT
    orgs, places = (ORG_FR, PLACE_FR) if lang == "fr" else (ORG_EN, PLACE_EN)
    people = {n: (rng.choice(first), rng.choice(last)) for n in ("", "2")}
    while people["2"][0] == people[""][0] or people["2"][1] == people[""][1]:
        people["2"] = (rng.choice(first), rng.choice(last))
    org, place = rng.sample(orgs, 2), rng.sample(places, 2)
    slots = {}
    for i, n in enumerate(("", "2")):
        f, l = people[n]
        slots |= {f"P{n}": f"{f} {l}", f"F{n}": f, f"L{n}": l, f"O{n}": org[i], f"C{n}": place[i]}
    values = []

    def put(match):
        values.append(slots[match[1]])
        return slots[match[1]]

    return re.sub(r"\{([PFLOC]2?)\}", put, template), values


def main():
    rng = random.Random(20261218)
    out = []
    for lang, templates in (("fr", FR), ("en", EN)):
        for t, (category, template, safe) in enumerate(templates):
            for k in range(6):
                foreign = k % 3 == 2
                text, values = fill(rng, template, lang, foreign)
                if category == "lower":
                    for v in set(values):
                        text = text.replace(v, v.lower())
                    values = [v.lower() for v in values]
                if category == "upper":
                    for v in set(values):
                        text = text.replace(v, v.upper())
                    values = [v.upper() for v in values]
                out.append({
                    "id": f"{lang}-{category}-{t}-{k}", "category": category + ("_foreign" if foreign else ""),
                    "lang": lang, "split": "test" if t % 2 else "dev", "text": text,
                    "sensitive": list(dict.fromkeys(values)), "safe": safe,
                })
    for i, (lang, text) in enumerate(CLEAN):
        out.append({"id": f"clean-{i}", "category": "clean", "lang": lang, "split": "test" if i % 2 else "dev",
                    "text": text, "sensitive": [], "safe": [text]})
    for case in out:
        sys.stdout.write(json.dumps(case, ensure_ascii=False) + "\n")


if __name__ == "__main__":
    main()
