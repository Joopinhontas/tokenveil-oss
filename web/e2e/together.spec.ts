import AxeBuilder from "@axe-core/playwright";
import type { Browser, Page } from "@playwright/test";
import { enter, expect, field, send, test } from "./support";

/** Two accounts, each with its own browser, in the same conversation at the same time. */

interface Scene {
  project: number;
  name: string;
  /** The colleague, already signed in. */
  paul: Page;
  user: string;
  errors: string[];
  end: () => Promise<void>;
}

async function scene(camille: Page, browser: Browser, baseURL: string, options: object = {}): Promise<Scene> {
  const stamp = `${Date.now()}${Math.floor(Math.random() * 1000)}`;
  const user = `paul.${stamp}`;
  const name = `Projet commun ${stamp}`;
  const password = "phrase de passe fictive";
  const api = camille.request;
  expect((await api.post("/api/admin/users", { data: { username: user, password, role: "user" } })).ok()).toBe(true);
  const { id: project } = await (await api.post("/api/projects", { data: { name } })).json();
  await api.put(`/api/projects/${project}/members`, { data: { everyone: null, members: [{ username: user, role: "use" }] } });

  const context = await browser.newContext({ baseURL, locale: "fr-FR", storageState: { cookies: [], origins: [] }, ...options });
  await enter(context, user, password);
  const paul = await context.newPage();
  const errors: string[] = [];
  paul.on("pageerror", (error) => errors.push(error.message));
  return {
    project,
    name,
    paul,
    user,
    errors,
    end: async () => {
      await context.close();
      await api.delete(`/api/projects/${project}`);
      await api.delete(`/api/admin/users/${user}`);
      expect(errors).toEqual([]);
    },
  };
}

/** Writes the first message through the page, then opens the conversation: two gestures. */
async function openTogether(camille: Page, project: number, text: string): Promise<string> {
  await camille.goto(`/#/projects/${project}/new`);
  await field(camille).fill(text);
  await send(camille).click();
  await expect(reply(camille)).toContainText("Je suis l'IA de démonstration");
  await expect(camille.locator("article time").last()).toBeAttached();
  await camille.getByRole("button", { name: "Ouvrir aux membres du projet" }).click();
  await camille.getByRole("dialog").getByRole("button", { name: "Ouvrir la conversation" }).click();
  await expect(camille.getByRole("button", { name: "Ouverte aux membres du projet" })).toBeVisible();
  return new URL(camille.url()).hash;
}

const reply = (page: Page) => page.getByRole("article", { name: "Réponse" }).last();
/** Long enough to be looked at while its reply is written. */
const SLOW = `Prends ton temps, Hugo Lefèvre attend. ${"Le réseau tombe chaque matin depuis lundi. ".repeat(20)}`;
const by = (page: Page, name: string) => page.getByRole("article", { name, exact: true });
const write = async (page: Page, text: string) => {
  await field(page).fill(text);
  await send(page).click();
};

test("private at first, then read and written by two people at once", async ({ page, browser, baseURL }) => {
  const { paul, project, user, end } = await scene(page, browser, baseURL!);
  await page.goto(`/#/projects/${project}/new`);
  await field(page).fill("Rappeler Claire Morel au 06 39 98 12 45");
  await send(page).click();
  await expect(reply(page)).toContainText("Claire Morel");
  await expect(page).toHaveURL(/#\/c\/\d+/);
  const hash = new URL(page.url()).hash;

  // Private: not in the project of the colleague, and its address says nothing.
  await paul.goto(`/#/projects/${project}`);
  await expect(paul.getByText("Aucune conversation dans ce projet.")).toBeVisible();
  await paul.goto(`/${hash}`);
  await expect(paul.getByText("Cette conversation n'existe plus.")).toBeVisible();

  // Two gestures, with what it changes said before.
  await page.getByRole("button", { name: "Ouvrir aux membres du projet" }).click();
  await expect(page.getByRole("dialog")).toContainText("vraies valeurs, y compris ceux déjà échangés");
  await page.getByRole("dialog").getByRole("button", { name: "Ouvrir la conversation" }).click();
  await expect(page.getByRole("button", { name: "Ouverte aux membres du projet" })).toBeVisible();

  await paul.goto(`/#/projects/${project}`);
  await paul.getByRole("listitem").filter({ hasText: "Non lu" }).getByRole("link").click();
  await expect(by(paul, process.env.SEED_USER!)).toContainText("06 39 98 12 45");
  // Only the one who keeps it may close, rename or delete it.
  await expect(paul.locator("main header").getByRole("button")).toHaveCount(0);

  await field(paul).pressSequentially("Prends ton temps. Et Hugo Lefèvre ?");
  await expect(page.getByText(`${user} écrit`)).toBeVisible();
  await send(paul).click();

  // The message and its reply appear on both sides while the reply is written.
  await expect(by(page, user)).toContainText("Hugo Lefèvre");
  await expect(page.getByText(`Réponse à ${user} en cours`)).toBeVisible();
  await expect(reply(page)).toContainText("Je suis l'IA");
  await expect(reply(paul)).toContainText("Je suis l'IA");
  await expect(field(paul)).toHaveValue("");

  // Meanwhile another message is refused, said, and stays in the field.
  await write(page, "Et moi alors ?");
  await expect(page.getByText("Une réponse est en cours.", { exact: false })).toBeVisible();
  await expect(field(page)).toHaveValue("Et moi alors ?");

  await expect(reply(page)).toContainText("Hugo Lefèvre", { timeout: 15_000 });
  await expect(page.getByText(`Réponse à ${user} en cours`)).toHaveCount(0);
  await expect(page.getByText("Une réponse est en cours.", { exact: false })).toHaveCount(0);
  await send(page).click();
  await expect(by(paul, process.env.SEED_USER!).last()).toContainText("Et moi alors ?");
  await expect(paul.getByRole("article")).toHaveCount(6);
  await expect(page.getByRole("article")).toHaveCount(6);

  // The AI knew who spoke, by a token.
  await page.keyboard.press("Alt+v");
  await expect(by(page, user).locator(".author")).not.toContainText(user);
  await by(page, user).getByRole("button", { name: /Voir ce qui est parti/ }).click();
  const inspector = page.getByRole("complementary", { name: "Ce qui est parti" });
  await expect(inspector.locator("pre")).toContainText(/^\[From <PERSON_\d+>\]/);
  await expect(inspector.locator("pre")).not.toContainText(user);
  await end();
});

test("the asker and the author may stop a reply, what was written stays", async ({ page, browser, baseURL }) => {
  const { paul, project, end } = await scene(page, browser, baseURL!);
  const hash = await openTogether(page, project, "Bonjour");
  await paul.goto(`/${hash}`);
  await expect(paul.getByRole("article")).toHaveCount(2);
  for (const [turn, stopper] of [paul, page].entries()) {
    await write(paul, SLOW);
    await expect(page.getByRole("article")).toHaveCount(2 * turn + 4);
    await expect(reply(page)).toContainText("Je suis");
    await stopper.getByRole("button", { name: "Arrêter" }).click();
    await expect(reply(paul)).toContainText("Réponse coupée");
    await expect(reply(page)).toContainText("Réponse coupée");
    await expect(stopper.getByRole("button", { name: "Arrêter" })).toHaveCount(0);
  }
  // A colleague who did not ask cannot stop the author.
  await write(page, SLOW);
  await expect(paul.getByText(`Réponse à ${process.env.SEED_USER} en cours`)).toBeVisible();
  await expect(page.getByRole("button", { name: "Arrêter" })).toBeVisible();
  await expect(paul.getByRole("button", { name: "Arrêter" })).toHaveCount(0);
  await end();
});

test("a cut line comes back without loss nor repetition", async ({ page, browser, baseURL }) => {
  const { paul, project, end } = await scene(page, browser, baseURL!);
  const hash = await openTogether(page, project, "Bonjour");
  await paul.goto(`/${hash}`);
  await expect(paul.getByRole("article")).toHaveCount(2);
  await write(page, "Prends ton temps, premier message pendant la coupure");
  await expect(reply(paul)).toContainText("Je suis");
  // The reply is being written: the line falls, the reply ends, another follows.
  await paul.evaluate(() => {
    const real = window.fetch;
    Object.assign(window, { real });
    window.fetch = () => Promise.reject(new TypeError("cut"));
    Object.defineProperty(document, "hidden", { value: true, configurable: true });
    document.dispatchEvent(new Event("visibilitychange"));
    Object.defineProperty(document, "hidden", { value: false, configurable: true });
    document.dispatchEvent(new Event("visibilitychange"));
  });
  await expect(paul.getByText("Connexion coupée, nouvel essai")).toBeVisible();
  await expect(reply(page)).toContainText("pendant la coupure", { timeout: 15_000 });
  // Whole: a message sent before its last word is refused.
  await expect(page.getByRole("button", { name: "Arrêter" })).toHaveCount(0);
  await write(page, "Deuxième message");
  await expect(reply(page)).toContainText("Deuxième message");
  await expect(paul.getByText("Deuxième message")).toHaveCount(0);
  await paul.evaluate(() => void (window.fetch = (window as unknown as { real: typeof fetch }).real));
  await expect(paul.getByRole("article")).toHaveCount(6, { timeout: 20_000 });
  await expect(reply(paul)).toContainText("Deuxième message");
  expect(await paul.getByRole("article").allInnerTexts()).toHaveLength(6);
  await end();
});

for (const loss of ["closed by its author", "taken off the project"] as const) {
  test(`a right lost during a reply empties the page: ${loss}`, async ({ page, browser, baseURL }) => {
    const { paul, project, end } = await scene(page, browser, baseURL!);
    const hash = await openTogether(page, project, "Rappeler Claire Morel");
    await paul.goto(`/${hash}`);
    await expect(paul.getByRole("article")).toHaveCount(2);
    if (loss === "closed by its author") {
      await page.getByRole("button", { name: "Ouverte aux membres du projet" }).click();
      await page.getByRole("dialog").getByRole("button", { name: "Refermer" }).click();
      await expect(page.getByRole("button", { name: "Ouvrir aux membres du projet" })).toBeVisible();
    } else {
      await write(page, SLOW);
      await expect(paul.getByText(`Réponse à ${process.env.SEED_USER} en cours`)).toBeVisible();
      await page.request.put(`/api/projects/${project}/members`, { data: { everyone: null, members: [] } });
    }
    await expect(paul.getByText("Cette conversation n'est plus ouverte pour vous.")).toBeVisible();
    await expect(paul.getByText("Claire Morel")).toHaveCount(0);
    await expect(field(paul)).toHaveCount(0);
    await expect(page.getByRole("article").first()).toContainText("Claire Morel");
    await end();
  });
}

test("two tabs of the same account, and a message in clear that everybody sees as such", async ({ page, browser, baseURL }) => {
  const { paul, project, user, end } = await scene(page, browser, baseURL!);
  const hash = await openTogether(page, project, "Bonjour");
  await paul.goto(`/${hash}`);
  const other = await paul.context().newPage();
  await other.goto(`/${hash}`);
  await expect(other.getByRole("article")).toHaveCount(2);
  await paul.getByRole("switch", { name: /mas/i }).click();
  await field(paul).fill("Claire Morel arrive");
  await paul.getByRole("button", { name: "Envoyer en clair" }).click();
  for (const reader of [paul, other]) await expect(by(reader, "Vous").locator(".word")).toHaveText("En clair");
  await expect(by(page, user).locator(".word")).toHaveText("En clair");
  for (const reader of [page, paul, other]) await expect(reader.getByRole("article")).toHaveCount(4);
  await end();
});

test("a new message is marked in the list until it is read", async ({ page, browser, baseURL }) => {
  const { paul, project, end } = await scene(page, browser, baseURL!);
  const hash = await openTogether(page, project, "Bonjour");
  await page.goto("/#/terms");
  await paul.goto(`/${hash}`);
  await write(paul, "Salut");
  await expect(reply(paul)).toContainText("Salut");
  await page.evaluate(() => document.dispatchEvent(new Event("visibilitychange")));
  const item = page.locator(`nav a[href="${hash}"]`);
  await expect(item).toContainText("Non lu");
  await item.click();
  await expect(page.getByRole("article")).toHaveCount(4);
  await page.goto("/#/terms");
  await page.evaluate(() => document.dispatchEvent(new Event("visibilitychange")));
  await page.waitForTimeout(500);
  await expect(item).not.toContainText("Non lu");
  await end();
});

for (const colorScheme of ["light", "dark"] as const) {
  test(`fits a phone and stays readable: ${colorScheme}`, async ({ page, browser, baseURL, browserName }) => {
    // Firefox has no emulation of a phone: there the size and the touch remain.
    const phone = { colorScheme, viewport: { width: 390, height: 844 }, hasTouch: true, ...(browserName !== "firefox" && { isMobile: true }) };
    const { paul, project, user, end } = await scene(page, browser, baseURL!, phone);
    const hash = await openTogether(page, project, "Rappeler Claire Morel");
    await page.emulateMedia({ colorScheme });
    await paul.goto(`/${hash}`);
    await expect(paul.getByRole("article")).toHaveCount(2);
    await write(paul, SLOW);
    await expect(page.getByText(`Réponse à ${user} en cours`)).toBeVisible();
    for (const where of [page, paul]) {
      const { violations } = await new AxeBuilder({ page: where as never })
        .withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"])
        .analyze();
      expect(violations.map((item) => `${item.id} ${item.nodes[0]?.target}`)).toEqual([]);
    }
    const wide = await paul.evaluate(() => document.documentElement.scrollWidth > innerWidth);
    expect(wide).toBe(false);
    if (process.env.SHOTS) {
      await page.screenshot({ path: `${process.env.SHOTS}/desk-${colorScheme}.png` });
      await paul.screenshot({ path: `${process.env.SHOTS}/phone-${colorScheme}.png` });
      await paul.getByRole("button", { name: "Arrêter" }).tap();
      await page.getByRole("button", { name: "Ouverte aux membres du projet" }).click();
      await page.screenshot({ path: `${process.env.SHOTS}/close-${colorScheme}.png` });
    }
    await end();
  });
}

test("a program runs in the page of the person who asked, and everybody reads what it gave", async ({ page, browser, baseURL }) => {
  test.setTimeout(120_000);
  await page.request.post("/api/admin/tools", {
    data: { web: true, web_address: process.env.E2E_AI ?? "http://127.0.0.1:18605", web_provider: false, code: true },
  });
  const { paul, project, end } = await scene(page, browser, baseURL!);
  const hash = await openTogether(page, project, "Bonjour");
  await paul.goto(`/${hash}`);
  await paul.getByRole("button", { name: "Outils" }).click();
  await paul.getByRole("switch", { name: "Exécuter du code" }).click();
  await paul.keyboard.press("Escape");
  const code = 'print("Claire Morel", 6 * 7)\nopen("/output/bilan.csv", "w").write("a")';
  await write(paul, `Exécute :\n\`\`\`python\n${code}\n\`\`\``);

  const ask = (who: Page) => who.getByRole("group", { name: "L'IA veut exécuter ce programme" });
  await expect(ask(paul)).toBeVisible();
  await expect(page.getByText("Un programme attend un accord")).toBeVisible();
  await expect(ask(page)).toHaveCount(0);
  await ask(paul).getByRole("button", { name: "Exécuter", exact: true }).click();

  await expect(paul.getByRole("button", { name: "Télécharger bilan.csv" })).toBeVisible({ timeout: 60_000 });
  await expect(reply(page)).toContainText(/Claire Morel[^]*42/, { timeout: 20_000 });
  await expect(reply(page).getByText("bilan.csv", { exact: true })).toBeVisible();
  await expect(page.getByRole("button", { name: "Télécharger bilan.csv" })).toHaveCount(0);

  // Leaving in the middle of a call ends it for everybody.
  await write(paul, "Exécute :\n```python\nprint(1)\n```");
  await expect(ask(paul)).toBeVisible();
  await paul.close();
  await expect(page.getByText("La page qui l'exécutait s'est fermée.")).toBeVisible({ timeout: 10_000 });
  await end();
});
