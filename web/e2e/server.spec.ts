import { expect, field, masked, send, test } from "./support";

/** One test for each thing that did not hold against the real server. */

test("the installation left halfway asks to sign in, then resumes at its step", async ({ browser, baseURL }) => {
  const context = await browser.newContext({ baseURL: baseURL!, locale: "fr-FR", storageState: { cookies: [], origins: [] } });
  const page = await context.newPage();
  await page.route("**/api/setup/status", (route) => route.fulfill({ json: { needed: true, step: "provider" } }));
  await page.goto("/");
  await expect(page.getByRole("heading", { name: "Reprenez l'installation" })).toBeVisible();
  await page.getByLabel("Identifiant").fill(process.env.SEED_USER!);
  await page.getByLabel("Mot de passe", { exact: true }).fill(process.env.SEED_PASSWORD!);
  await page.getByRole("button", { name: "Se connecter" }).click();
  await expect(page.getByRole("heading", { name: "Connectez une IA" })).toBeVisible();
  await context.close();
});

test("an error of the server is said in the language of the page", async ({ page, quiet }) => {
  await page.route("**/api/preferences", (route) =>
    route.request().method() === "GET" ? route.fulfill({ json: { language: "en" } }) : route.continue(),
  );
  await page.goto("/#/admin/users");
  await page.getByRole("button", { name: "Add a user" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("Username").fill("claire.morel");
  await dialog.locator("button[type=submit]").click();
  await expect(dialog.getByText("This user name is already taken", { exact: false })).toBeVisible();
  quiet.length = 0; // The browser logs the refusal.
});

test("an address where no AI answers is said in words, next to its contract", async ({ page }) => {
  await page.goto("/#/admin/contract");
  await expect(page.getByText("IA de démonstration")).toBeVisible();
  await page.getByRole("button", { name: "Connecter un contrat" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("Fournisseur").selectOption("compatible");
  await dialog.getByLabel("Adresse de l'API").fill("http://127.0.0.1:9/v1");
  await dialog.locator("button[type=submit]").click();
  await expect(dialog).toHaveCount(0);
  await expect(page.getByText("Impossible de joindre l'IA.", { exact: false })).toBeVisible();
  await expect(page.locator("main").getByText("Injoignable").first()).toBeVisible();

  const all: { id: string; hint: string }[] = await (await page.request.get("/api/admin/connections")).json();
  for (const { id, hint } of all) if (hint.includes(":9/")) await page.request.delete(`/api/admin/connections/${id}`);
});

test("a project: its documents answer, a chat leaves it and comes back", async ({ page }) => {
  const name = `Essai ${Date.now()}`;
  await page.goto("/#/projects");
  await page.getByRole("button", { name: "Créer un projet" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("Nom", { exact: true }).fill(name);
  await dialog.getByRole("button", { name: "Créer un projet" }).click();
  await expect(page.getByRole("heading", { name })).toBeVisible();
  await page.locator("main input[type=file]").setInputFiles({
    name: "contacts.md",
    mimeType: "text/markdown",
    buffer: Buffer.from("# Contacts\n\nClaire Morel, 06 39 98 12 45"),
  });
  await expect(page.getByRole("listitem").filter({ hasText: "contacts.md" })).toBeVisible();

  // What was read is shown at once.
  await expect(dialog).toContainText("06 39 98 12 45");
  await page.keyboard.press("Escape");

  await page.locator("main").getByRole("link", { name: "Nouvelle conversation" }).click();
  await expect(page.locator("main")).toContainText(`Dans le projet ${name}`);
  await field(page).fill("Qui appeler à Lyon ?");
  await send(page).click();
  await expect(page.getByRole("article", { name: "Réponse" })).toContainText("démonstration");
  await expect(page.getByText("1 document du projet")).toBeVisible();

  const header = page.locator("main header").first();
  const move = async (to: string) => {
    await page.locator("main").getByRole("button", { name: "Plus d'actions" }).click();
    await page.getByRole("menuitem", { name: "Changer de projet" }).click();
    await dialog.getByRole("radio", { name: to }).check({ force: true });
    await dialog.getByRole("button", { name: "Déplacer" }).click();
    await expect(dialog).toHaveCount(0);
  };
  await move("Aucun projet");
  await expect(header).not.toContainText(name);
  await move(name);
  await expect(header).toContainText(name);
});

test("a message refused because the project is closed explains it and gives the text back", async ({ page, quiet }) => {
  await page.route("**/messages/stream", (route) => route.fulfill({ status: 409, json: { code: "project_unavailable" } }));
  await page.goto("/#/");
  await field(page).fill("Rappeler Claire Morel au 06 39 98 12 45");
  await expect(masked(page, 2)).toBeVisible();
  await send(page).click();
  await expect(page.getByText("Rien n'est parti.")).toBeVisible();
  await expect(page.getByText("Vous n'avez plus accès à ce projet.")).toBeVisible();
  await expect(field(page)).toHaveValue(/Claire Morel/);
  quiet.length = 0;
});

test("the page asks what the server offers instead of trying addresses", async ({ page }) => {
  const missing: string[] = [];
  page.on("response", (response) => {
    if (response.status() === 404) missing.push(response.url());
  });
  const features = page.waitForResponse("**/api/features");
  await page.goto("/#/");
  expect(await (await features).json()).toMatchObject({ chat_files: true, project_files: true });
  await expect(field(page)).toBeVisible();
  await page.waitForLoadState("networkidle");
  expect(missing).toEqual([]);
});

test("an employee gives a project away, then changes their password", async ({ page, browser, baseURL }) => {
  const person = `essai.${Date.now()}`;
  const [old, next] = ["phrase provisoire fictive", "nouvelle phrase fictive"];
  await page.request.post("/api/admin/users", { data: { username: person, password: old, role: "user" } });

  const context = await browser.newContext({ baseURL: baseURL!, locale: "fr-FR", storageState: { cookies: [], origins: [] } });
  const theirs = await context.newPage();
  const signIn = async (password: string) => {
    await theirs.getByLabel("Identifiant").fill(person);
    await theirs.getByLabel("Mot de passe", { exact: true }).fill(password);
    await theirs.getByRole("button", { name: "Se connecter" }).click();
  };
  await theirs.goto("/");
  await signIn(old);
  await expect(field(theirs)).toBeVisible();
  await theirs.request.post("/api/custom-terms", { data: { term: "Projet Cigogne", label: "PROJET" } });
  const { id } = await (await theirs.request.post("/api/projects", { data: { name: `Projet de ${person}` } })).json();

  await theirs.goto(`/#/projects/${id}`);
  await theirs.locator("main").getByRole("button", { name: "Plus d'actions" }).click();
  await theirs.getByRole("menuitem", { name: "Donner à un collègue" }).click();
  const dialog = theirs.getByRole("dialog");
  await dialog.getByLabel("Identifiant d'un collègue").fill("personne.ici");
  await dialog.getByRole("button", { name: "Donner le projet" }).click();
  await expect(dialog.getByText("L'un de ces noms n'a pas de compte ici.", { exact: false })).toBeVisible();
  await dialog.getByLabel("Identifiant d'un collègue").fill(process.env.SEED_USER!);
  await dialog.getByRole("button", { name: "Donner le projet" }).click();
  // Said until it is read: this term no longer protects the project.
  await expect(dialog.getByText("Un de vos termes protégés ne couvre plus ce projet.", { exact: false })).toBeVisible();
  await dialog.getByRole("button", { name: "J'ai compris" }).click();
  await expect(dialog).toHaveCount(0);
  await expect(theirs.locator("main").getByRole("button", { name: "Partager" })).toHaveCount(0);

  await theirs.goto("/#/settings");
  await theirs.getByLabel("Mot de passe actuel").fill("pas le bon");
  await theirs.getByLabel("Nouveau mot de passe").fill(next);
  await theirs.getByRole("button", { name: "Changer le mot de passe" }).click();
  await expect(theirs.getByText("Le mot de passe actuel n'est pas le bon.")).toBeVisible();
  await theirs.getByLabel("Mot de passe actuel").fill(old);
  await theirs.getByRole("button", { name: "Changer le mot de passe" }).click();
  await expect(theirs.getByRole("button", { name: "Se connecter" })).toBeVisible();
  await signIn(next);
  await expect(theirs.getByRole("button", { name: "Changer le mot de passe" })).toBeVisible();
  await context.close();

  await page.request.delete(`/api/projects/${id}`);
  await page.request.delete(`/api/admin/users/${person}`);
});
