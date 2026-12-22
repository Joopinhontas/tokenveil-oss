// Fills an empty TokenVeil instance with fictitious data, through the public HTTP routes only.
// Usage: SETUP_CODE=... SEED_USER=... SEED_PASSWORD=... node demo/seed.mjs http://127.0.0.1:8500
// SETUP_CODE is the code the server prints at its first start. SEED_AI is the address of the AI
// the server will ask, by default the pretend one of demo/provider.mjs.
// Names, companies, numbers and addresses are invented. Phone numbers use the ranges that
// ARCEP reserves for fiction, public IP addresses use the documentation ranges (RFC 5737).
const [base = "http://127.0.0.1:8500"] = process.argv.slice(2);
const { SEED_USER: username, SEED_PASSWORD: password, SETUP_CODE: code, SEED_AI = "http://127.0.0.1:18605/v1" } = process.env;
if (!username || !password) throw new Error("SEED_USER and SEED_PASSWORD are required");

let cookie = "";
async function call(method, path, body, { allowFailure = false } = {}) {
  const isForm = body instanceof FormData;
  const res = await fetch(base + path, {
    method,
    headers: { cookie, ...(body && !isForm ? { "content-type": "application/json" } : {}) },
    body: isForm ? body : body && JSON.stringify(body),
  });
  const setCookie = res.headers.get("set-cookie");
  if (setCookie) cookie = setCookie.split(";")[0];
  const text = await res.text();
  if (!res.ok && !allowFailure) throw new Error(`${method} ${path}: ${res.status} ${text}`);
  try {
    return JSON.parse(text);
  } catch {
    return text;
  }
}

const conversations = [
  {
    title: "Modèle de mail pour un retard de livraison",
    turns: [
      "Rédige un mail court à Madame Nadia Benali (nadia.benali@menuiserie-caro.example, 06 39 98 41 07) : sa commande partira mardi. Remercie-la pour sa patience.",
    ],
  },
  {
    title: "Relire la clause de confidentialité du contrat de sous-traitance avant signature par la direction juridique",
    turns: [
      "Relis cette clause : « La société Ateliers Vauban, représentée par Monsieur Étienne Garnier, confie à Madame Sophie Lambert la maintenance du site de Grenoble. Règlement par virement sur le compte FR76 3000 6000 0112 3456 7890 189. » Y a-t-il une ambiguïté ?",
    ],
  },
  {
    title: "Comprendre une erreur 502 au pic de charge",
    turns: [
      "Voici un extrait du journal :\n\n```\n2026-11-03T09:12:44Z srv-web-02.interne.local nginx: upstream timed out client: 203.0.113.48, server: 10.24.8.15\n2026-11-03T09:12:51Z srv-web-02.interne.local app: user=hugo.lefevre login from 10.24.8.77\n```\n\nPourquoi ces 502 ?",
      "Le serveur 10.24.8.15 a 8 Go de mémoire. Est-ce que ça suffit ?",
    ],
  },
  {
    title: "Formule Excel pour un échéancier",
    turns: ["Donne-moi une formule Excel qui répartit un total sur douze mois."],
    anonymize: false,
  },
  {
    title: "VPN en panne au bureau de Lyon",
    favorite: true,
    turns: [
      "Bonjour, Claire Morel (claire.morel@ateliers-vauban.example, 06 39 98 12 45) n'arrive plus à se connecter au VPN depuis Lyon.\n\nSon poste est en 10.24.8.31 et le serveur VPN répond sur 203.0.113.17. Le journal affiche « TLS handshake failed » depuis ce matin. Par où commencer ?",
      "Claire Morel confirme que son collègue Hugo Lefèvre a le même problème depuis 10.24.8.32. Ça change quelque chose ?",
    ],
  },
];

if (code) await call("POST", "/api/setup/admin", { code, username, password });
await call("POST", "/api/login", { username, password });
if (code) {
  const { id } = await call("POST", "/api/admin/connections", {
    provider: "compatible", name: "IA de démonstration", models: [], groups: [], credentials: { base_url: SEED_AI },
  });
  const test = await call("POST", `/api/admin/connections/${id}/test`);
  if (!test.ok) throw new Error(`The AI does not answer: ${JSON.stringify(test)}`);
  await call("POST", "/api/setup/complete");
}
await call("POST", "/api/preferences", { display_name: "Camille Roux" });

for (const term of [
  { term: "Projet Phoenix", label: "PROJET" },
  { term: "Vauban Horizon 2028", label: "PROJET", locked: true },
  { term: "MERCURE-\\d{4}", label: "DOSSIER", is_regex: true, locked: true },
  { term: "salle Turquoise", label: "LIEU_INTERNE" },
]) {
  await call("POST", "/api/custom-terms", term);
}

const { provider, connection_id, models } = (await call("GET", "/api/models")).catalog[0];
for (const conversation of conversations) {
  const { id } = await call("POST", "/api/conversations", { title: conversation.title });
  for (const content of conversation.turns) {
    await call("POST", `/api/conversations/${id}/messages/stream`, {
      content,
      anonymize: conversation.anonymize ?? true,
      provider,
      connection_id,
      model: models[0].id,
    });
  }
  if (conversation.favorite) await call("PATCH", `/api/conversations/${id}`, { favorite: true });
}

const note =
  "Compte rendu du 12 novembre\n\nPrésents : Claire Morel, Hugo Lefèvre, Nadia Benali.\n" +
  "Le site de Lyon passe sur le Projet Phoenix en janvier. Contact : 06 39 98 12 45.\n" +
  "Dossier MERCURE-4821 à clôturer avant vendredi.\n";
await call("POST", "/api/mapping-share", { content: note, title: "Compte rendu pour Claude Code", expires_in_hours: 168, export_allowed: true });
const old = await call("POST", "/api/mapping-share", { content: "Rappeler Hugo Lefèvre au 06 39 98 77 10.", title: "Rappel support", expires_in_hours: 24 });
await call("POST", `/api/mapping-share/${old.share_code}/revoke`);

await call("POST", "/api/keys", { label: "Pipeline de tri des tickets", expires_in_days: 90, kind: "api" });
await call("POST", "/api/keys", { label: "Poste de Camille", kind: "extension" });

for (const [name, role] of [["claire.morel", "user"], ["hugo.lefevre", "user"], ["nadia.benali", "admin"], ["etienne.garnier-de-la-rochebrune", "user"]]) {
  await call("POST", "/api/admin/users", { username: name, password: crypto.randomUUID(), role });
}

const project = await call("POST", "/api/projects", {
  name: "Renouvellement du VPN",
  description: "Remplacer le boîtier de Lyon avant mars",
  instructions: "Réponds en points courts, pour l'équipe réseau.",
});
await call("POST", `/api/projects/${project.id}/items`, { name: "Compte rendu du 12 novembre", content: note });
const file = new FormData();
file.append("file", new File([`# Procédure\n\n${note}`], "procedure.md", { type: "text/markdown" }));
await call("POST", `/api/projects/${project.id}/files`, file);
await call("PUT", `/api/projects/${project.id}/members`, { everyone: null, members: [{ username: "nadia.benali", role: "use" }] });
console.log("Seeded", base);
