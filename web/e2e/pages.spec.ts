import { enter, expect, field, test } from "./support";

test("masks a text for another AI, then brings the reply back", async ({ page }) => {
  await page.goto("/#/share");
  await page.getByLabel("Écrivez ou collez votre texte", { exact: true }).fill("Rappeler Nadia Benali demain.");
  await page.getByRole("button", { name: "Masquer et copier" }).click();
  const main = page.locator("main");
  await expect(main).toContainText("PERSON_1");
  await expect(main).toContainText("Version masquée copiée");

  // Looking at something else in between must not lose the way back.
  await page.goto("/#/terms");
  await page.goto("/#/share");
  await page.getByLabel("Rapportez sa réponse ici").fill("C'est fait pour <PERSON_1>, pas pour <PERSON_7>.");
  await page.getByRole("button", { name: "Retrouver les vraies valeurs" }).click();
  await expect(page.locator("main [data-view=real]")).toContainText("C'est fait pour Nadia Benali");
  await expect(main).toContainText("Un jeton est inconnu");
});

test("takes up an earlier masked text", async ({ page }) => {
  const name = `Essai ${Date.now()}`;
  await page.goto("/#/share");
  await page.getByLabel("Écrivez ou collez votre texte", { exact: true }).fill("Appeler Hugo Lefèvre.");
  await page.getByText("Options", { exact: true }).click();
  await page.getByLabel("Nom de l'échange").fill(name);
  await page.getByRole("button", { name: "Masquer et copier" }).click();
  await expect(page.locator("main")).toContainText("Version masquée copiée");
  await page.getByRole("link", { name: "Échanges précédents" }).click();
  await page.getByRole("listitem").filter({ hasText: name }).getByRole("button", { name: "Coller une réponse" }).click();
  await page.getByLabel("Rapportez sa réponse ici").fill("<PERSON_1> est prévenu.");
  await page.getByRole("button", { name: "Retrouver les vraies valeurs" }).click();
  await expect(page.locator("main [data-view=real]")).toContainText("Hugo Lefèvre");
});

test("adds and removes a protected term", async ({ page }) => {
  const term = `Projet Essai ${Date.now()}`;
  await page.goto("/#/terms");
  await page.getByLabel("Terme", { exact: true }).fill(term);
  await page.getByRole("button", { name: "Protéger ce terme" }).click();
  const line = page.getByRole("listitem").filter({ hasText: term });
  await expect(line).toBeVisible();
  await line.getByRole("button", { name: "Plus d'actions" }).click();
  await page.getByRole("menuitem", { name: "Supprimer" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Supprimer" }).click();
  await expect(line).toHaveCount(0);
});

test("imports a list, sees what is set aside, replaces it and deletes it", async ({ page }) => {
  const name = `Clients ${Date.now()}`;
  await page.goto("/#/terms");
  await page.getByRole("button", { name: "Ajouter une liste" }).click();
  const dialog = page.getByRole("dialog");
  // Written by a spreadsheet for Windows: one byte for each accent.
  const csv = Buffer.from("Raison sociale;Type\nKervoal Énergie SAS;client\nOrange;client\nkervoal énergie sas;client\n", "latin1");
  await dialog.locator("input[type=file]").setInputFiles({ name: `${name}.csv`, mimeType: "text/csv", buffer: csv });
  await expect(dialog.getByLabel("Nom de la liste")).toHaveValue(name);
  await dialog.getByRole("button", { name: "Vérifier la liste" }).click();
  await expect(dialog).toContainText("Kervoal Énergie");
  await expect(dialog).toContainText("1 doublon retiré.");
  await expect(dialog).toContainText("1 terme écarté");
  // With and without the legal form.
  await expect(dialog.getByRole("button", { name: "Protéger 2 termes" })).toBeVisible();
  await dialog.getByRole("checkbox", { name: "Orange mot courant" }).check();
  await dialog.getByRole("button", { name: "Protéger 3 termes" }).click();
  const line = page.getByRole("listitem").filter({ hasText: name });
  await expect(line).toContainText("3 termes");
  // The terms never come back to a page.
  await expect(page.locator("main")).not.toContainText("Kervoal");

  await line.getByRole("button", { name: "Plus d'actions" }).click();
  await page.getByRole("menuitem", { name: "Remplacer" }).click();
  await dialog.getByLabel("Noms").fill("Batirec Ouest");
  await dialog.getByRole("button", { name: "Vérifier la liste" }).click();
  await dialog.getByRole("button", { name: "Protéger 1 terme" }).click();
  await expect(line).toContainText("1 terme,");
  await line.getByRole("button", { name: "Plus d'actions" }).click();
  await page.getByRole("menuitem", { name: "Supprimer" }).click();
  await dialog.getByRole("button", { name: "Supprimer" }).click();
  await expect(line).toHaveCount(0);
});

test("creates a key, shown once, then deletes it", async ({ page }) => {
  const name = `Essai ${Date.now()}`;
  await page.goto("/#/settings/keys");
  await page.getByRole("button", { name: "Créer une clé" }).click();
  await page.getByLabel("À quoi sert-elle ?").fill(name);
  await page.getByRole("dialog").getByRole("button", { name: "Créer une clé" }).click();
  await expect(page.getByText("Elle ne sera plus jamais affichée.")).toBeVisible();
  await page.getByRole("button", { name: "C'est copié" }).click();
  const line = page.getByRole("listitem").filter({ hasText: name });
  await line.getByRole("button").click();
  await page.getByRole("dialog").getByRole("button", { name: "Supprimer" }).click();
  await expect(line).toHaveCount(0);
});

test("creates and removes a user", async ({ page }) => {
  const name = `essai.${Date.now()}`;
  await page.goto("/#/admin/users");
  await page.getByRole("button", { name: "Ajouter un utilisateur" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("Identifiant").fill(name);
  await expect(dialog.getByLabel("Mot de passe provisoire")).not.toHaveValue("");
  await dialog.locator("button[type=submit]").click();
  const line = page.getByRole("listitem").filter({ hasText: name });
  await expect(line).toBeVisible();
  await line.getByRole("button", { name: "Plus d'actions" }).click();
  await page.getByRole("menuitem", { name: "Supprimer" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Supprimer" }).click();
  await expect(line).toHaveCount(0);
});

test("the journal holds counts, never values", async ({ page }) => {
  await page.goto("/#/admin/audit");
  await expect(page.getByRole("table")).toContainText("Personne");
  await expect(page.getByRole("table")).not.toContainText("Claire");
});

test("a file joins a message only where the server reads files, and the old files page is gone", async ({ page }) => {
  const menu = page.getByRole("navigation", { name: "Navigation" });
  // The old address opens a conversation: files are masked for elsewhere under "Copier ailleurs".
  await page.goto("/#/files");
  await expect(page.getByRole("heading", { name: "Écrivez normalement." })).toBeVisible();
  await expect(menu.getByRole("link", { name: "Fichiers" })).toHaveCount(0);
  await expect(menu.getByRole("link", { name: "Copier ailleurs" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Joindre un fichier" })).toBeVisible();

  await page.route("**/api/features", (route) => route.fulfill({ json: { chat_files: false, project_files: true } }));
  await page.reload();
  await expect(field(page)).toBeVisible();
  await expect(page.locator("form.composer input[type=file]")).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Joindre un fichier" })).toHaveCount(0);
});

test("the requests of the company are listed, without their content", async ({ page }) => {
  await page.goto("/#/admin/activity");
  await expect(page.getByRole("table")).toContainText("Cette application");
  await expect(page.getByRole("table")).not.toContainText("Claire");
});

test("language and theme change at once", async ({ page }) => {
  await page.route("**/api/preferences", (route) =>
    route.request().method() === "POST" ? route.fulfill({ json: route.request().postDataJSON() }) : route.continue(),
  );
  await page.goto("/#/settings/general");
  await page.getByLabel("Langue").selectOption("en");
  await expect(page.getByRole("heading", { name: "General" })).toBeVisible();
  await expect(page.locator("html")).toHaveAttribute("lang", "en");
  await page.getByText("Dark", { exact: true }).click();
  await expect(page.locator("html")).toHaveAttribute("data-theme", "dark");
});

test("an unreachable server says so", async ({ page, quiet }) => {
  await page.route("**/api/**", (route) => route.abort());
  await page.goto("/");
  await expect(page.getByText("TokenVeil ne répond pas")).toBeVisible();
  quiet.length = 0;
});

test("the same people in a directory made again", async ({ page }) => {
  const users = await (await page.request.get("/api/admin/users")).json();
  const renewed = (username: string, closed: string | null, closed_before: boolean) => ({
    username, role: "user", created_at: 1, closed, new_identifier: { id: `new-${username}`, closed_before },
  });
  const list = [...users, renewed("ana", null, false), renewed("ben", "gone", false), renewed("cleo", "gone", true)];
  let sent: unknown;
  await page.route("**/api/admin/users", (route) => route.fulfill({ json: sent ? users : list }));
  await page.route("**/api/admin/users/same-person", (route) => {
    sent = route.request().postDataJSON();
    return route.fulfill({ json: { ok: true } });
  });
  await page.goto("/#/admin/users");
  await expect(page.getByText("L'annuaire donne un nouvel identifiant à 3 comptes")).toBeVisible();
  await page.getByRole("button", { name: "Vérifier" }).click();
  const dialog = page.getByRole("dialog");
  // Whoever had left before is not proposed.
  await expect(dialog.getByRole("checkbox", { name: "ana" })).toBeChecked();
  await expect(dialog.getByRole("checkbox", { name: /^cleo/ })).not.toBeChecked();
  await dialog.getByRole("button", { name: "Annuler" }).click();

  const line = page.getByRole("listitem").filter({ hasText: "cleo" });
  await line.getByRole("button", { name: "Plus d'actions" }).click();
  await page.getByRole("menuitem", { name: "C'est la même personne" }).click();
  await expect(dialog.getByRole("checkbox")).toHaveCount(1);
  await dialog.getByRole("button", { name: "Annuler" }).click();

  await page.getByRole("button", { name: "Vérifier" }).click();
  await dialog.getByRole("button", { name: "Confirmer 2 comptes" }).click();
  await expect(page.getByText("2 comptes confirmés")).toBeVisible();
  expect(sent).toEqual({ users: [{ username: "ana", id: "new-ana" }, { username: "ben", id: "new-ben" }] });
  await expect(page.getByRole("button", { name: "Vérifier" })).toHaveCount(0);
});

test("the project of somebody who left goes to a colleague, the administrator sees nothing of it", async ({ page, browser, baseURL }) => {
  const [leaver, heir] = [`part.${Date.now()}`, `reste.${Date.now()}`];
  const password = "une longue phrase fictive";
  for (const username of [leaver, heir]) {
    expect((await page.request.post("/api/admin/users", { data: { username, password, role: "user" } })).ok()).toBe(true);
  }
  const theirs = await browser.newContext({ baseURL, storageState: { cookies: [], origins: [] } });
  await enter(theirs, leaver, password);
  const { id } = await (await theirs.request.post("/api/projects", { data: { name: "Nom secret" } })).json();
  await theirs.close();

  await page.goto("/#/admin/projects");
  await page.getByLabel("Chercher un propriétaire ou un numéro").or(page.getByRole("heading", { name: "Projets et propriétaires" })).first().waitFor();
  const line = page.getByRole("listitem").filter({ hasText: `Projet ${id}, à` });
  await expect(line).toContainText(leaver);
  await expect(page.locator("main")).not.toContainText("Nom secret");
  await line.getByRole("button", { name: `Donner le projet ${id}` }).click();
  const dialog = page.getByRole("dialog", { name: `Donner le projet ${id}` });
  await expect(dialog).toContainText(`${leaver} peut encore le modifier`);
  await dialog.getByLabel("Identifiant d'un collègue").fill(heir);
  await dialog.getByRole("button", { name: "Donner le projet" }).click();
  await expect(line).toContainText(heir);
  await expect(dialog).toHaveCount(0);
  expect((await page.request.get(`/api/projects/${id}`)).status()).toBe(404);
});

test("the directory is chosen once its address is known", async ({ page }) => {
  const sent: string[] = [];
  page.on("request", (request) => request.method() === "POST" && sent.push(request.url()));
  await page.goto("/#/admin/directory");
  await page.getByRole("radio", { name: /Annuaire LDAP/ }).check();
  await expect(page.getByText("Rien n'a encore changé.")).toBeVisible();
  // As the example of the address says.
  const secure = page.getByRole("switch", { name: "Connexion chiffrée (LDAPS)" });
  await expect(secure).toBeChecked();
  await page.getByLabel("Adresse du serveur").fill("ldaps://annuaire.example");
  await expect(secure).toBeDisabled();
  await page.getByLabel("Adresse du serveur").fill("ldap://annuaire.example");
  await secure.click();
  await expect(secure).not.toBeChecked();
  await expect(page.getByRole("button", { name: "Enregistrer et utiliser l'annuaire" })).toBeVisible();
  await page.getByRole("radio", { name: /Comptes TokenVeil/ }).check();
  await expect(page.getByLabel("Adresse du serveur")).toHaveCount(0);
  expect(sent).toEqual([]);
});

test("a followed group is added once, however fast the clicks", async ({ page }) => {
  let added = 0;
  await page.route("**/api/admin/auth-backend", (route) => route.fulfill({ json: { backend: "ldap", locked: [] } }));
  await page.route("**/api/admin/ldap-tenants", async (route) => {
    if (route.request().method() === "GET") return route.fulfill({ json: [] });
    added++;
    await new Promise((done) => setTimeout(done, 400));
    return route.fulfill({ json: { id: 1 } });
  });
  await page.goto("/#/admin/directory");
  await page.getByRole("button", { name: "Ajouter un groupe" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("Nom", { exact: true }).fill("Support");
  await dialog.getByLabel("DN du groupe").fill("CN=Support,DC=example");
  await dialog.locator("form").evaluate((form: HTMLFormElement) => {
    form.requestSubmit();
    form.requestSubmit();
  });
  await expect(dialog).toHaveCount(0);
  expect(added).toBe(1);
});
