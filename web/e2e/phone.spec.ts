import { expect, field, test } from "./support";

test("menu, conversation and inspector fit a phone", async ({ page }) => {
  await page.goto("/#/");
  await page.getByRole("button", { name: "Ouvrir le menu" }).tap();
  await page.getByRole("link", { name: "VPN en panne au bureau de Lyon" }).tap();
  await page.getByRole("button", { name: /valeurs masquées\. Voir/ }).first().tap();
  await expect(page.getByRole("dialog", { name: "Ce qui est parti" })).toContainText("<PERSON_1>");
});

test("Enter adds a line, the button sends", async ({ page }) => {
  await page.goto("/#/");
  await field(page).fill("Bonjour");
  await field(page).press("Enter");
  await expect(field(page)).toHaveValue("Bonjour\n");
  await page.getByRole("button", { name: "Envoyer masqué" }).tap();
  await expect(page.getByRole("article", { name: "Réponse" })).toContainText("démonstration");
});

const PAGES = [
  "#/", "#/projects", "#/projects/1", "#/share", "#/share/history", "#/terms", "#/settings/general", "#/settings/models", "#/settings/keys",
  "#/settings/history", "#/admin/users", "#/admin/directory", "#/admin/entities", "#/admin/audit",
  "#/admin/contract", "#/admin/workstations", "#/admin/usage", "#/admin/projects", "#/admin/tools", "#/admin/activity", "#/settings/coding", "#/settings/activity",
  "#/settings/memory", "#/admin/memory", "#/admin/connectors",
];
test("no page is wider than the screen, the menu button covers nothing", async ({ page }) => {
  for (const hash of PAGES) {
    await page.goto(`/${hash}`);
    await page.locator("main h1").first().waitFor();
    const report = await page.evaluate(() => {
      const wide = [...document.querySelectorAll("main *")].filter((node) => {
        const box = node.getBoundingClientRect();
        return box.width > 0 && box.right > innerWidth + 1 && !node.closest("nav, pre, .md-table");
      }).length;
      const burger = document.querySelector(".burger")!.getBoundingClientRect();
      const title = document.querySelector("main h1")!.getBoundingClientRect();
      return { wide, covered: title.top < burger.bottom - 8 && title.left < burger.right };
    });
    expect(report, hash).toEqual({ wide: 0, covered: false });
  }
});

test("the text of a page passes under the menu button, not behind it", async ({ page }) => {
  await page.goto("/#/terms");
  await page.locator("main h1").waitFor();
  const behind = await page.evaluate(async () => {
    const scroller = document.querySelector("main > div")!;
    scroller.scrollTop = 120;
    await new Promise((done) => requestAnimationFrame(done));
    const { left, right, top, bottom } = document.querySelector(".burger")!.getBoundingClientRect();
    return document.elementsFromPoint((left + right) / 2, (top + bottom) / 2).findIndex((node) => node.matches(".page"));
  });
  // The strip belongs to the page: it is the first thing under the button.
  expect(behind).toBeLessThanOrEqual(3);
  expect(await page.locator("main .page").evaluate((node) => getComputedStyle(node, "::before").position)).toBe("sticky");
});

test("the search closes with a finger", async ({ page }) => {
  await page.goto("/#/");
  await page.getByRole("button", { name: "Ouvrir le menu" }).tap();
  await page.getByRole("button", { name: "Rechercher" }).tap();
  const dialog = page.getByRole("dialog", { name: "Rechercher ou agir" });
  await dialog.getByRole("combobox").fill("cles");
  await expect(dialog.getByRole("option", { name: "Réglages : Clés API" })).toBeVisible();
  await dialog.getByRole("button", { name: "Fermer" }).tap();
  await expect(dialog).toHaveCount(0);
});

test("always masking a selected word is one press, with nothing in the way", async ({ page }) => {
  await page.goto("/#/");
  await field(page).fill("Le dossier Orchidée avance.");
  await field(page).evaluate((area: HTMLTextAreaElement) => area.setSelectionRange(11, 19));
  const button = page.getByRole("button", { name: "Toujours masquer" });
  await expect(button).toBeVisible();
  // The choice of the model would be half under it.
  await expect(page.locator("form.composer button[aria-haspopup]").last()).toBeHidden();
  await button.click();
  await expect(page.getByText("« Orchidée » sera toujours masqué.")).toBeVisible();
});
