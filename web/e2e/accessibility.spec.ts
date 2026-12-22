import AxeBuilder from "@axe-core/playwright";
import type { Page } from "@playwright/test";
import { expect, field, masked, openDemo, test } from "./support";

const REAL = [
  "#/", "#/projects", "#/projects/1", "#/projects/1/new", "#/share", "#/share/restore", "#/share/history", "#/terms", "#/settings/general", "#/settings/models",
  "#/settings/keys", "#/settings/history", "#/admin/users", "#/admin/directory", "#/admin/entities",
  "#/admin/audit", "#/admin/contract", "#/admin/workstations", "#/admin/usage", "#/admin/projects", "#/admin/tools", "#/admin/connectors", "#/admin/activity", "#/settings/connectors", "#/settings/coding", "#/settings/activity",
  "#/settings/memory", "#/admin/memory",
];
const DEMO = [
  "#/demo", "#/demo/setup", "#/projects", "#/projects/1", "#/c/901", "#/c/903", "#/admin/projects", "#/admin/tools", "#/admin/contract", "#/admin/usage", "#/admin/directory", "#/admin/activity",
  "#/settings/coding", "#/settings/activity", "#/settings/models", "#/settings/memory", "#/settings/connectors", "#/admin/memory", "#/admin/connectors",
  "#/c/902", "#/projects/3",
  "#/settings/coding", "#/settings/activity", "#/settings/models", "#/terms", "#/admin/users",
];

// The cast: axe ships its own copy of the Playwright types.
async function audit(page: Page, where: string) {
  const { violations } = await new AxeBuilder({ page: page as never })
    .withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"])
    .analyze();
  expect(violations.map((item) => `${where}: ${item.id} ${item.nodes[0]?.target} (${item.nodes.length})`)).toEqual([]);
}

for (const colorScheme of ["light", "dark"] as const) {
  test.describe(colorScheme, () => {
    test.use({ colorScheme });
    test.setTimeout(120_000);

    test("pages", async ({ page }) => {
      for (const hash of REAL) {
        await page.goto(`/${hash}`);
        await page.locator("main h1").first().waitFor();
        await page.waitForLoadState("networkidle");
        await audit(page, hash);
      }
    });

    test("demonstration", async ({ page }) => {
      for (const hash of DEMO) {
        await openDemo(page, hash);
        await page.locator("main h1").first().waitFor();
        await page.waitForTimeout(300);
        await audit(page, hash);
      }
    });

    test("conversation, veiled view, inspector, palette, model picker", async ({ page }) => {
      await page.goto("/#/");
      await field(page).fill("Rappeler Claire Morel au 06 39 98 12 45, poste 10.24.8.31.");
      await expect(masked(page, 3)).toBeVisible();
      await audit(page, "typing");
      await page.getByRole("button", { name: /^Modèle/ }).click();
      await audit(page, "models");
      await page.keyboard.press("Escape");
      await page.keyboard.press("Control+k");
      await page.waitForTimeout(300);
      await audit(page, "palette");
      await page.keyboard.press("Escape");
      await page.getByRole("link", { name: "VPN en panne au bureau de Lyon" }).click();
      await page.getByRole("article").first().waitFor();
      await audit(page, "conversation");
      await page.keyboard.press("Alt+v");
      await page.getByRole("button", { name: /valeurs masquées\. Voir/ }).first().click();
      await page.waitForTimeout(600);
      await audit(page, "veiled");
    });

    test("a list of terms and its preview", async ({ page }) => {
      await openDemo(page, "#/terms");
      await page.getByRole("button", { name: "Ajouter une liste" }).click();
      const dialog = page.getByRole("dialog");
      await dialog.getByLabel("Nom de la liste").fill("Clients");
      await dialog.getByLabel("Noms").fill("Batirec\nOrange");
      await dialog.getByRole("button", { name: "Vérifier la liste" }).click();
      await expect(dialog).toContainText("1 terme écarté");
      await page.waitForTimeout(300);
      await audit(page, "list of terms");
    });

    test("signed out", async ({ browser, baseURL, quiet }) => {
      const context = await browser.newContext({ baseURL: baseURL!, colorScheme, storageState: { cookies: [], origins: [] } });
      const page = await context.newPage();
      await page.goto("/");
      await page.getByRole("button", { name: "Se connecter" }).waitFor();
      await audit(page, "login");
      await context.close();
      quiet.length = 0;
    });
  });
}
