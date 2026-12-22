// Takes the same pictures of every screen, for reviews. CAPTURE_BROWSER=firefox or webkit changes the browser,
// CAPTURE_BROWSER_PATH its program when it is not the one Playwright downloaded.
// Usage: SEED_USER=... SEED_PASSWORD=... node scripts/captures.mjs <base url> <output folder> [device,...] [theme,...] [screen,...]
// The instance must be seeded with demo/seed.mjs and built with VITE_DEMO=1.
import { mkdirSync } from "node:fs";
import { chromium, firefox, webkit } from "@playwright/test";

const [base, out, devices = "desktop,mobile", themes = "light,dark", only = ""] = process.argv.slice(2);
const { SEED_USER: username, SEED_PASSWORD: password, UI_LANGUAGE: language } = process.env;
if (!base || !out || !username || !password) throw new Error("Usage: see the top of this file");
mkdirSync(out, { recursive: true });

const SIZES = { desktop: { width: 1440, height: 900 }, mobile: { width: 390, height: 844 } };
const TYPED = "Peux-tu rappeler Claire Morel au 06 39 98 12 45 à propos du Projet Phoenix ? Son poste est en 10.24.8.31.";

const open = (hash) => (page) => page.goto(`${base}/${hash}`);
const type = async (page, text) => {
  await page.goto(`${base}/#/`);
  await page.locator("form.composer textarea").fill(text);
  await page.waitForTimeout(1500);
};
const thread = async (page) => {
  await page.goto(`${base}/#/`);
  const { id } = (await (await page.request.get(`${base}/api/conversations`)).json()).find((item) => item.title.startsWith("VPN"));
  await page.goto(`${base}/#/c/${id}`);
  await page.waitForTimeout(700);
  await page.evaluate(() => document.querySelectorAll("main *").forEach((node) => (node.scrollTop = 0)));
};

const SCREENS = {
  accueil: open("#/"),
  saisie: (page) => type(page, TYPED),
  conversation: thread,
  "conversation-voilee": async (page) => {
    await thread(page);
    await page.keyboard.press("Alt+v");
  },
  "envoi-detail": async (page) => {
    await thread(page);
    await page.locator("article.user button.seal").first().click();
  },
  modeles: async (page) => {
    await page.goto(`${base}/#/`);
    await page.locator("form.composer button[aria-haspopup]").first().click();
  },
  recherche: async (page) => {
    await page.goto(`${base}/#/`);
    await page.keyboard.press("Control+k");
  },
  projets: open("#/projects"),
  projet: open("#/projects/1"),
  "projet-nouvelle-conversation": open("#/projects/1/new"),
  "projet-partage": async (page) => {
    await page.goto(`${base}/#/projects/1`);
    await page.locator("main header button").first().click();
  },
  partage: open("#/share"),
  "partage-retour": async (page) => {
    await page.goto(`${base}/#/share`);
    await page
      .locator("main textarea")
      .fill("Bonjour, Claire Morel (claire.morel@vauban.example) ne joint plus le serveur 10.24.8.31 depuis Lyon.");
    await page.locator("main button[type=submit]").click();
    await page.locator("main .sheet.veiled").waitFor();
    await page
      .locator("main textarea")
      .fill("Bonjour <PERSON_1>,\n\nLe serveur <IP_INTERNAL_1> répond de nouveau. Peux-tu réessayer depuis <LOCATION_1> ?");
    await page.locator("main button[type=submit]").click();
    await page.locator("main [data-view=real]").waitFor();
  },
  "partage-historique": open("#/share/history"),
  "mots-cles": open("#/terms"),
  "auto-detection": async (page) => {
    await page.goto(`${base}/#/terms`);
    await page.locator("main details summary").last().click();
  },
  preferences: open("#/settings/general"),
  "comptes-ia": open("#/settings/models"),
  "cles-api": open("#/settings/keys"),
  "reglages-outils": open("#/settings/coding"),
  historique: open("#/settings/history"),
  "admin-utilisateurs": open("#/admin/users"),
  "admin-annuaire": open("#/admin/directory"),
  "admin-entites": open("#/admin/entities"),
  "admin-audit": open("#/admin/audit"),
  "admin-contrats": open("#/admin/contract"),
  "admin-projets": open("#/admin/projects"),
  "admin-demandes": open("#/admin/activity"),
  "erreur-fournisseur": async (page) => {
    await type(page, "Panne fournisseur : rappeler Claire Morel");
    await page.locator("form.composer button[type=submit]").click();
    await page.waitForTimeout(2500);
  },
};

/** Screens of the labelled demonstration, where the browser plays the server. */
const wizard = (steps) => async (page) => {
  await page.goto(`${base}/#/demo`);
  await page.goto(`${base}/#/demo/setup`);
  const submit = async () => {
    await page.locator("main .btn-main").last().click();
    await page.waitForTimeout(1500);
  };
  const text = page.locator("main input:visible:not([type=radio]):not([type=checkbox])");
  if (steps > 1) {
    await text.nth(0).fill("4821-7730");
    await text.nth(2).fill(crypto.randomUUID());
    await submit();
  }
  if (steps > 2) {
    for (const field of await text.all()) if (!(await field.inputValue())) await field.fill("cle-fictive-0042");
    await submit();
  }
  if (steps > 3) await submit();
};
const DEMO = {
  demo: open("#/demo"),
  "assistant-1-administrateur": wizard(1),
  "assistant-2-fournisseur": wizard(2),
  "assistant-3-connexion": wizard(3),
  "assistant-4-verification": wizard(4),
  "admin-contrat": open("#/admin/contract"),
  "admin-consommation": open("#/admin/usage"),
  "admin-connexion-sso": open("#/admin/directory"),
  "projet-ferme": open("#/c/903"),
  "outils-developpeur": open("#/settings/coding"),
  "mon-activite": open("#/settings/activity"),
  "comptes-personnels": open("#/settings/models"),
  "modeles-entreprise": async (page) => {
    await page.goto(`${base}/#/`);
    await page.locator("form.composer button[aria-haspopup]").first().click();
  },
};

const wanted = (name) => !only || only.split(",").some((item) => name.startsWith(item));
const browser = await { chromium, firefox, webkit }[process.env.CAPTURE_BROWSER ?? "chromium"].launch({ executablePath: process.env.CAPTURE_BROWSER_PATH });
const problems = [];

async function run(device, theme) {
  const context = await browser.newContext({
    viewport: SIZES[device],
    locale: language === "en" ? "en-GB" : "fr-FR",
    colorScheme: theme,
    ...(process.env.CAPTURE_BROWSER !== "firefox" && { isMobile: device === "mobile" }),
    hasTouch: device === "mobile",
  });
  const page = await context.newPage();
  let current = "";
  page.on("console", (message) => {
    if (message.type() === "error") problems.push(`${current} ${device} ${theme}: ${message.text().slice(0, 160)}`);
  });
  page.on("pageerror", (error) => problems.push(`${current} ${device} ${theme}: ${error.message.slice(0, 200)}`));
  const shoot = async (screens) => {
    for (const [name, prepare] of Object.entries(screens)) {
      if (!wanted(name)) continue;
      current = name;
      // Each screen starts from a fresh document.
      await page.goto("about:blank");
      try {
        await prepare(page);
      } catch (error) {
        problems.push(`${name} ${device} ${theme}: ${error.message.split("\n")[0]}`);
      }
      await page.waitForTimeout(700);
      const wide = await page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
      if (wide > 0) problems.push(`${name} ${device} ${theme}: ${wide}px too wide`);
      await page.screenshot({ path: `${out}/${name}-${device}-${theme}.jpg`, type: "jpeg", quality: 82 });
    }
  };
  await shoot({ login: open("") });
  const answer = await context.request.post(`${base}/api/login`, { data: { username, password } });
  if (!answer.ok()) throw new Error(await answer.text());
  if (language) await context.request.post(`${base}/api/preferences`, { data: { language } });
  await shoot(SCREENS);
  await page.goto("about:blank");
  await page.goto(`${base}/#/demo`);
  await shoot(DEMO);
  await context.close();
}

await Promise.all(devices.split(",").flatMap((device) => themes.split(",").map((theme) => run(device, theme))));
await browser.close();
console.log(problems.join("\n") || "No problem");
