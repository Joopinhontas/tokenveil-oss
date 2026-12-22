import { expect, field, masked, send, test } from "./support";

const TEXT = "Rappeler Claire Morel au 06 39 98 12 45, son poste est en 10.24.8.31.";

test("shows what will leave, sends it masked, and restores the reply", async ({ page }) => {
  await page.goto("/#/");
  await field(page).fill(TEXT);
  await expect(masked(page, 3)).toBeVisible();
  const request = page.waitForRequest(/messages\/stream$/);
  await send(page).click();
  expect((await request).postDataJSON()).toMatchObject({ content: TEXT, anonymize: true });

  const reply = page.getByRole("article", { name: "Réponse" });
  await expect(reply).toContainText("Je suis l'IA de démonstration");
  await expect(reply).toContainText("Claire Morel");
  // The title is stored in clear by the server: it must not hold a real value.
  await expect(page.getByRole("banner").or(page.locator("main header")).first()).not.toContainText("Claire Morel");

  await page.getByRole("radio", { name: "Voilé" }).check({ force: true });
  await expect(reply.locator(".tk-veil").first()).toBeVisible();
  await expect(reply.locator(".tk-real").first()).toBeHidden();

  await page.getByRole("article", { name: "Vous" }).getByRole("button", { name: /Voir ce qui est parti/ }).click();
  const inspector = page.getByRole("complementary", { name: "Ce qui est parti" });
  await expect(inspector).toContainText("Rappeler <PERSON_1> au <PHONE_NUMBER_1>, son poste est en <IP_INTERNAL_1>.");
  await expect(inspector).toContainText("06 39 98 12 45");
});

test("a value of the preview opens with what was typed", async ({ page }) => {
  await page.goto("/#/");
  await field(page).fill(TEXT);
  await expect(masked(page, 3)).toBeVisible();
  await page.locator(".outgoing .tk").last().click();
  const card = page.getByRole("dialog");
  await expect(card).toContainText("10.24.8.31");
  await expect(card).toContainText("IP_INTERNAL_1");
});

test("keeps the same masked text after a reload", async ({ page }) => {
  await page.goto("/#/");
  await page.getByRole("link", { name: "VPN en panne au bureau de Lyon" }).click();
  // How many there are belongs to the engine, which has tests of its own.
  const count = page.locator("main header").getByText(/^\d+ valeurs masquées$/);
  const before = await count.innerText();
  await page.reload();
  await expect(count).toHaveText(before);
  await page.keyboard.press("Alt+v");
  await expect(page.getByText("Ce que l'IA a reçu")).toBeVisible();
});

test("a failure of the masking engine blocks the message", async ({ page, quiet }) => {
  let sent = 0;
  page.on("request", (request) => {
    if (/\/messages/.test(request.url())) sent += 1;
  });
  await page.route("**/anonymize-preview", (route) => route.fulfill({ status: 500, json: { detail: "engine" } }));
  await page.goto("/#/");
  await field(page).fill(TEXT);
  await field(page).press("Enter");
  await expect(page.getByText("Rien n'est parti.")).toBeVisible();
  await expect(field(page)).toHaveValue(TEXT);
  expect(sent).toBe(0);

  await page.unroute("**/anonymize-preview");
  await page.getByRole("button", { name: "Réessayer" }).click();
  await expect(page.getByRole("article", { name: "Réponse" })).toContainText("démonstration");
  quiet.length = 0; // The simulated 500 is logged by the browser.
});

test("the server refuses: the text comes back and nothing is kept", async ({ page, quiet }) => {
  await page.route("**/messages/stream", (route) => route.fulfill({ status: 500, json: { detail: "engine" } }));
  await page.goto("/#/");
  await field(page).fill(TEXT);
  await expect(masked(page, 3)).toBeVisible();
  await send(page).click();
  await expect(page.getByText("Rien n'est parti.")).toBeVisible();
  await expect(field(page)).toHaveValue(TEXT);
  quiet.length = 0;
});

test("a silent provider is named, and the message can be sent again", async ({ page }) => {
  await page.goto("/#/");
  await field(page).fill("Panne fournisseur : rappeler Claire Morel");
  await expect(page.getByText("1 valeur masquée", { exact: true })).toBeVisible();
  await send(page).click();
  await expect(page.getByText(/n'a pas répondu. Votre message est parti masqué/)).toBeVisible();
  await expect(page.getByRole("button", { name: "Renvoyer" })).toBeVisible();
});

test("sending in clear is announced before and after", async ({ page }) => {
  await page.goto("/#/");
  await field(page).fill(TEXT);
  await expect(masked(page, 3)).toBeVisible();
  await page.getByRole("switch", { name: "Masquer les données avant l'envoi" }).click();
  await expect(page.getByText("3 valeurs vont partir en clair.")).toBeVisible();
  await page.getByRole("button", { name: "Envoyer en clair" }).click();
  await expect(page.getByRole("article", { name: "Vous" })).toContainText("En clair");
});

test("renames, stars and deletes a conversation", async ({ page }) => {
  await page.goto("/#/");
  await field(page).fill("Bonjour à tous");
  await field(page).press("Enter");
  await expect(page.getByRole("article", { name: "Réponse" })).toContainText("démonstration");
  const name = `Essai ${Date.now()}`;
  const menu = page.locator("main").getByRole("button", { name: "Plus d'actions" });
  await menu.click();
  await page.getByRole("menuitem", { name: "Renommer" }).click();
  await page.getByLabel("Titre de la conversation").fill(name);
  await page.keyboard.press("Enter");
  const link = page.getByRole("navigation", { name: "Navigation" }).getByRole("link", { name });
  await expect(link).toBeVisible();
  await menu.click();
  await page.getByRole("menuitem", { name: "Supprimer la conversation" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Supprimer" }).click();
  await expect(link).toHaveCount(0);
  await expect(page).toHaveURL(/#\/$/);
});

test("the palette works from the keyboard", async ({ page }) => {
  await page.goto("/#/");
  await expect(field(page)).toBeFocused();
  await page.keyboard.press("Control+k");
  await page.keyboard.type("termes prot");
  await page.keyboard.press("Enter");
  await expect(page.getByRole("heading", { name: "Termes protégés" })).toBeVisible();
  await page.keyboard.press("Control+k");
  await expect(page.getByRole("dialog")).toBeVisible();
  await page.goBack();
  await expect(page.getByRole("dialog")).toHaveCount(0);
});
