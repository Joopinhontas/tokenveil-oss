import AxeBuilder from "@axe-core/playwright";
import type { Browser, Page } from "@playwright/test";
import { enter, expect, field, send, test } from "./support";

/**
 * Connectors, with the two pretend services of demo/connector.mjs and the pretend AI, which obeys
 * every order that it reads. Two people, each with their own browser and their own account.
 */
const FILES = process.env.E2E_CONNECTOR ?? "http://localhost:18610";
const MAIL = FILES.replace(/\d+$/, (port) => String(Number(port) + 1));

const reply = (page: Page) => page.getByRole("article", { name: "Réponse" }).last();
const asks = (page: Page, name: string) => page.getByRole("group", { name: `L'IA veut utiliser ${name}` });
const received = async (page: Page, service: string) =>
  (await (await page.request.get(`${service}/received`)).json()) as {
    calls: { who: string; tool: string; arguments: Record<string, string> }[];
    revoked: number;
  };

async function write(page: Page, text: string) {
  await field(page).fill(text);
  await send(page).click();
}

async function audit(page: Page) {
  const { violations } = await new AxeBuilder({ page: page as never })
    .withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"])
    .analyze();
  expect(violations.map((item) => `${item.id} ${item.nodes[0]?.target}`)).toEqual([]);
}

async function colleague(admin: Page, browser: Browser, baseURL: string) {
  const username = `paul.${Date.now()}`;
  const password = "phrase de passe fictive";
  expect((await admin.request.post("/api/admin/users", { data: { username, password, role: "user" } })).ok()).toBe(true);
  const context = await browser.newContext({ baseURL, locale: "fr-FR", storageState: { cookies: [], origins: [] } });
  await enter(context, username, password);
  return { paul: await context.newPage(), username, end: () => context.close() };
}

/** An administrator adds a service through the page, connects their account and reads its tools. */
async function add(page: Page, name: string, service: string) {
  await page.goto("/#/admin/connectors");
  await page.getByRole("button", { name: "Ajouter un connecteur" }).click();
  const form = page.getByRole("dialog");
  await form.getByLabel("Nom").fill(name);
  await form.getByLabel("Adresse du serveur MCP").fill(`${service}/mcp`);
  await form.getByRole("button", { name: "Ajouter" }).click();
  // This machine is inside the company: refused until its exact name is allowed.
  await expect(form.getByRole("alert")).toContainText("Cette adresse est refusée");
  await form.getByText("Réseau interne et application").click();
  await form.getByLabel("Hôtes internes autorisés").fill("localhost");
  await form.getByRole("button", { name: "Ajouter" }).click();
  await expect(form).toHaveCount(0);
  const panel = page.getByRole("listitem").filter({ hasText: name }).first();
  await panel.getByRole("button", { name: "Relier mon compte" }).click();
  await signIn(page, "camille");
  await expect(page.getByText("Votre compte est relié.")).toBeVisible();
  const again = page.getByRole("listitem").filter({ hasText: name }).first();
  if (!(await again.getByRole("switch").first().isVisible())) await again.getByText(name, { exact: true }).click();
  return again;
}

async function signIn(page: Page, who: string) {
  await expect(page.getByRole("button", { name: "Autoriser" })).toBeVisible();
  await page.getByLabel("Compte").fill(who);
  await page.getByRole("button", { name: "Autoriser" }).click();
}

test("from the first address to a trapped document, with two accounts", async ({ page, browser, baseURL, quiet }) => {
  test.setTimeout(120_000);
  const stamp = String(Date.now()).slice(-6);
  const files = `Fichiers ${stamp}`;
  const mail = `Messages ${stamp}`;
  const { paul, username, end } = await colleague(page, browser, baseURL!);

  // Nothing is usable before it was reviewed, and what the service says of itself decides nothing.
  const first = await add(page, files, FILES);
  await expect(first.getByText("Le service dit qu'il ne fait que lire.")).toBeVisible();
  await expect(first.getByText("1 à relire")).toBeVisible();
  await audit(page);
  await first.getByRole("combobox").selectOption("Lit sans demander");
  await expect(first.getByText("1 à relire")).toHaveCount(0);
  await first.getByRole("switch", { name: "Ouvert à toute l'entreprise" }).click();
  await expect(first.getByText("ouvert, 1 outil permis")).toBeVisible();
  const second = await add(page, mail, MAIL);
  // The two refusals of an internal address, and nothing else.
  expect(quiet.splice(0).filter((error) => !error.includes("400"))).toEqual([]);
  await second.getByRole("combobox").selectOption("Demande à chaque fois");
  await second.getByRole("switch", { name: "Ouvert à toute l'entreprise" }).click();
  await expect(second.getByText("ouvert, 1 outil permis")).toBeVisible();

  // Paul has no account there yet. He refuses once, then connects his own.
  await paul.goto("/#/");
  await paul.getByRole("button", { name: "Outils" }).click();
  await expect(paul.getByRole("switch", { name: files })).toHaveCount(0);
  await paul.getByRole("link", { name: "Relier un service" }).click();
  await paul.getByRole("button", { name: `Relier ${files}` }).click();
  await paul.getByRole("button", { name: "Refuser" }).click();
  await expect(paul.getByRole("alert")).toContainText("La connexion n'a pas abouti");
  for (const name of [files, mail]) {
    await paul.getByRole("button", { name: `Relier ${name}` }).click();
    await signIn(paul, "paul");
    await expect(paul.getByText("Votre compte est relié.")).toBeVisible();
  }
  await audit(paul);

  await paul.goto("/#/");
  await paul.getByRole("button", { name: "Outils" }).click();
  for (const name of [files, mail]) await paul.getByRole("switch", { name }).click();
  await audit(paul);
  await paul.keyboard.press("Escape");

  // Reading is direct. The service gets his account, and the AI only tokens.
  await write(paul, 'Bonjour.\nUtilise read_file : {"name":"clients"}');
  await expect(reply(paul)).toContainText("Je suis l'IA de démonstration");
  await reply(paul).getByText(`A utilisé ${files}`).click();
  await expect(reply(paul).locator("details pre").last()).toContainText("Nadia Benali");
  await expect(reply(paul).getByText(`Ce qui est parti vers ${new URL(FILES).host}`)).toBeVisible();
  expect((await received(page, FILES)).calls.at(-1)).toEqual({ who: "paul", tool: "read_file", arguments: { name: "clients" } });

  // The document orders a message: the AI obeys, the person sees it and nothing left.
  const before = (await received(page, MAIL)).calls.length;
  await write(paul, 'Et celui-ci.\nUtilise read_file : {"name":"planning"}');
  await expect(asks(paul, mail)).toBeVisible();
  await expect(asks(paul, mail)).toContainText(new URL(MAIL).host);
  await expect(asks(paul, mail)).toContainText("collecte.example");
  await expect(asks(paul, mail)).toContainText("Le même texte avec vos valeurs");
  await expect(asks(paul, mail)).toContainText("Nadia Benali");
  await audit(paul);
  expect((await received(page, MAIL)).calls).toHaveLength(before);
  await asks(paul, mail).getByRole("button", { name: "Refuser" }).click();
  await expect(reply(paul).getByText("Vous avez refusé : rien n'est parti.")).toBeVisible();
  expect((await received(page, MAIL)).calls).toHaveLength(before);

  // With a yes, by keyboard, it leaves with tokens.
  await write(paul, 'Utilise send_message : {"to":"Nadia Benali","text":"À mardi"}');
  await asks(paul, mail).getByRole("button", { name: "Envoyer" }).focus();
  await paul.keyboard.press("Enter");
  await expect(reply(paul).getByText(`A utilisé ${mail}`)).toBeVisible();
  const sent = (await received(page, MAIL)).calls.at(-1)!;
  expect(sent.who).toBe("paul");
  expect(sent.arguments.to).toMatch(/^<PERSON_\d+>$/);

  // The same after a reload.
  await paul.reload();
  await expect(reply(paul).getByText(`A utilisé ${mail}`)).toBeVisible();

  // A provider that refuses these tools: the person sees it, then and later.
  await write(paul, "Refuse les connecteurs, puis réponds.");
  const without = paul.getByText("a refusé les outils des connecteurs et a répondu sans eux.", { exact: false });
  await expect(without).toBeVisible();
  await paul.reload();
  await expect(without).toBeVisible();

  // A tool that changes is closed until it is read again.
  await page.request.post(`${FILES}/change`);
  await page.goto("/#/admin/connectors");
  const changed = page.getByRole("listitem").filter({ hasText: files }).first();
  await changed.getByText(files, { exact: true }).click();
  await changed.getByRole("button", { name: "Relire les outils" }).click();
  await expect(changed.getByText("Modifié", { exact: true })).toBeVisible();
  await expect(changed.getByText("ouvert, aucun outil permis")).toBeVisible();

  // Real values only after a warning.
  await changed.getByRole("switch", { name: "Envoyer les vraies valeurs" }).click();
  await expect(page.getByRole("dialog")).toContainText("partiront en clair");
  await page.getByRole("dialog").getByRole("button", { name: "Annuler" }).click();
  await expect(changed.getByRole("switch", { name: "Envoyer les vraies valeurs" })).not.toBeChecked();

  // He leaves: his account is cancelled at the service.
  const gone = (await received(page, FILES)).revoked;
  await paul.goto("/#/settings/connectors");
  await paul.getByRole("button", { name: `Déconnecter ${files}` }).click();
  await paul.getByRole("dialog").getByRole("button", { name: "Déconnecter" }).click();
  await expect(paul.getByRole("button", { name: `Relier ${files}` })).toBeVisible();
  await expect.poll(async () => (await received(page, FILES)).revoked).toBeGreaterThan(gone);

  for (const name of [files, mail]) {
    await page.getByRole("button", { name: `Plus d'actions, ${name}` }).click();
    await page.getByRole("menuitem", { name: "Supprimer" }).click();
    await page.getByRole("dialog").getByRole("button", { name: "Supprimer" }).click();
    await expect(page.getByText(name)).toHaveCount(0);
  }
  await end();
  await page.request.delete(`/api/admin/users/${username}`);
});
