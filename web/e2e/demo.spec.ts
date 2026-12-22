import { expect, field, openDemo, test } from "./support";

/** The labelled demonstration, where the browser plays the server. */
test("installs in five steps, with a wrong code and a refused key on the way", async ({ page }) => {
  await openDemo(page, "#/demo/setup");
  const next = page.locator("main .btn-main").last();
  await page.getByLabel("Code d'installation").fill("0000");
  await page.getByLabel("Mot de passe", { exact: true }).fill("a long enough password");
  await next.click();
  await expect(page.getByText("Ce n'est pas le code d'installation.", { exact: false })).toBeVisible();
  await page.getByLabel("Code d'installation").fill("4821");
  await next.click();

  await expect(page.getByRole("heading", { name: "Connectez une IA" })).toBeFocused();
  await page.getByLabel("Clé API").fill("refus");
  await next.click();
  await expect(page.getByText("L'IA refuse cette clé.", { exact: false })).toBeVisible();
  await page.getByLabel("Clé API").fill("fictitious");
  await next.click();

  await expect(page.getByRole("heading", { name: /se connectent-ils/ })).toBeVisible();
  await next.click();
  // Nothing to answer: every tool is off until somebody turns it on.
  await expect(page.getByRole("heading", { name: "Que peut utiliser l'IA ?" })).toBeFocused();
  await expect(page.getByRole("switch", { name: "Chercher sur le web" })).not.toBeChecked();
  await expect(page.getByRole("switch", { name: "Exécuter du code" })).not.toBeChecked();
  await next.click();
  await expect(page.getByRole("heading", { name: "Voyez-le fonctionner" })).toBeVisible();
  await expect(page.locator("main")).toContainText("PERSON_1");
  await next.click();
  await expect(page.getByRole("heading", { name: "Écrans de la démonstration" })).toBeVisible();
});

test("always says where a model comes from", async ({ page }) => {
  await openDemo(page, "#/");
  const picker = page.getByRole("button", { name: /^Modèle/ });
  await expect(picker).toContainText("Contrat entreprise");
  await picker.click();
  await page.getByRole("option", { name: "Claude Sonnet" }).last().click();
  await expect(picker).toContainText("Mon compte");
});

test("switching personal accounts off removes them, and says so once", async ({ page }) => {
  await openDemo(page, "#/admin/contract");
  await page.getByRole("switch", { name: "Claude" }).click();
  const dialog = page.getByRole("dialog");
  if (await dialog.isVisible()) await dialog.getByRole("button").last().click();
  await expect(page.getByRole("switch", { name: "Claude" })).not.toBeChecked();
  await page.goto("/#/settings/models");
  await expect(page.getByText("Votre entreprise a désactivé les comptes personnels", { exact: false })).toBeVisible();
  await page.goto("/#/");
  await page.getByRole("button", { name: /^Modèle/ }).click();
  await expect(page.getByText("Votre propre compte")).toHaveCount(0);
});

test("connects a company contract, a refused key explains itself", async ({ page }) => {
  await openDemo(page, "#/admin/contract");
  await page.getByRole("button", { name: "Connecter un contrat" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("Clé API").fill("refus");
  await dialog.locator("button[type=submit]").click();
  // Nothing is lost: the contract is there, with what is wrong and the way to repair it.
  await expect(dialog).toHaveCount(0);
  await expect(page.getByText("Le contrat est enregistré, mais il ne marche pas encore. L'IA refuse cette clé.", { exact: false })).toBeVisible();
  await page.getByRole("button", { name: "Remplacer la clé" }).last().click();
  await dialog.getByRole("button", { name: "Remplacer la clé" }).click();
  await dialog.getByLabel("Clé API").fill("fictitious-0042");
  await dialog.locator("button[type=submit]").click();
  await expect(dialog).toHaveCount(0);
  await expect(page.locator("main")).toContainText("0042");
});

test("usage, SSO, gateway and command are there", async ({ page }) => {
  await openDemo(page, "#/admin/usage");
  await page.getByText("Par modèle").click();
  await expect(page.getByRole("table")).toContainText("Claude");
  await page.goto("/#/admin/directory");
  await expect(page.getByText("Réglé par le serveur").first()).toBeVisible();
  await page.goto("/#/admin/activity");
  await expect(page.getByText("Bloqué, rien n'est parti")).toBeVisible();
  await page.goto("/#/settings/coding");
  await expect(page.locator("main")).toContainText(/\/connect\/claude-code\.(sh \| sh|ps1 \| iex)/);
});

test("nothing leaves the browser in the demonstration", async ({ page }) => {
  await openDemo(page, "#/");
  const calls: string[] = [];
  page.on("request", (request) => {
    if (request.url().includes("/api/")) calls.push(request.url());
  });
  await field(page).fill("Rappeler Claire Morel");
  await field(page).press("Enter");
  await expect(page.getByRole("article", { name: "Réponse" })).toContainText("écrite d'avance");
  expect(calls).toEqual([]);
});

test("a project: create it, give it a text, share it", async ({ page }) => {
  await openDemo(page, "#/projects");
  await expect(page.getByRole("main").getByRole("link", { name: "Renouvellement du VPN" })).toBeVisible();
  await page.getByRole("button", { name: "Créer un projet" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("Nom", { exact: true }).fill("Accueil des stagiaires");
  await dialog.getByRole("button", { name: "Créer un projet" }).click();
  await expect(page.getByRole("heading", { name: "Accueil des stagiaires" })).toBeVisible();

  await page.getByRole("button", { name: "Coller un texte" }).click();
  await dialog.getByLabel("Nom du texte").fill("Horaires");
  await dialog.getByLabel("Texte", { exact: true }).fill("Arrivée à 9 h.");
  await dialog.getByRole("button", { name: "Ajouter" }).click();
  await expect(page.getByRole("listitem").filter({ hasText: "Horaires" })).toBeVisible();

  await page.getByRole("button", { name: "Partager" }).click();
  await expect(dialog).toContainText("vraies valeurs");
  await dialog.getByLabel("Identifiant d'un collègue").fill("nadia.benali");
  await dialog.getByRole("button", { name: "Ajouter" }).click();
  await expect(dialog.getByRole("listitem").filter({ hasText: "nadia.benali" })).toBeVisible();
});

test("a conversation whose project was closed says so, and can leave it", async ({ page }) => {
  await openDemo(page, "#/c/903");
  await expect(page.getByText("Projet fermé pour vous")).toBeVisible();
  await page.getByRole("button", { name: "Sortir du projet" }).click();
  await expect(page.getByText("Projet fermé pour vous")).toHaveCount(0);
});
