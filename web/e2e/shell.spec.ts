import { expect, test } from "./support";

test("a click outside closes a dialog, unless something was written in it", async ({ page }) => {
  await page.goto("/#/settings/keys");
  await page.getByRole("button", { name: "Créer une clé" }).click();
  const label = page.getByRole("dialog").getByRole("textbox").first();
  await expect(label).toBeFocused();
  await label.fill("Tri des tickets");
  const box = (await label.boundingBox())!;
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(20, 20, { steps: 4 });
  await page.mouse.up();
  await expect(label).toHaveValue("Tri des tickets");
  await page.mouse.click(20, 20);
  await expect(label).toHaveValue("Tri des tickets");
  await label.fill("");
  await page.mouse.click(20, 20);
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("a key made for Claude Code is named already, stays until copied, and leads back", async ({ page }) => {
  await page.goto("/#/settings/coding");
  await page.getByRole("link", { name: "Créer une clé" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("button", { name: "Créer une clé" }).click();
  await expect(dialog.getByText(/^tkv_/)).toBeVisible();
  await page.mouse.click(20, 20);
  await dialog.getByRole("button", { name: "Copier" }).click();
  await dialog.getByRole("button", { name: "C'est copié" }).click();
  await expect(page.getByRole("heading", { name: "Claude Code et Codex" })).toBeVisible();
});

test("nothing moves the sheet itself, whatever a conversation holds", async ({ page }) => {
  await page.goto("/#/");
  await page.getByRole("link", { name: "VPN en panne au bureau de Lyon" }).click();
  await expect(page.locator("main .tk").first()).toBeVisible();
  const moved = await page.locator("main").evaluate((sheet) => {
    sheet.scrollTo(500, 500);
    return [sheet.scrollTop, sheet.scrollLeft, sheet.scrollHeight - sheet.clientHeight, sheet.scrollWidth - sheet.clientWidth];
  });
  expect(moved).toEqual([0, 0, 0, 0]);
});

test("an error is said above an open dialog, and what was typed stays", async ({ page, quiet }) => {
  await page.goto("/#/settings/keys");
  await page.getByRole("button", { name: "Créer une clé" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("textbox").first().fill("Tri des tickets");
  await page.route("**/api/keys", (route) => (route.request().method() === "POST" ? route.abort() : route.continue()));
  await dialog.getByRole("button", { name: "Créer une clé" }).click();
  const message = page.locator(".toast");
  await expect(message).toBeVisible();
  const box = (await message.boundingBox())!;
  // Drawn over the shade of the dialog: the browser keeps it on its top layer.
  expect(await page.locator(".toasts").evaluate((layer) => layer.matches(":popover-open"))).toBe(true);
  await page.mouse.click(box.x + box.width - 20, box.y + box.height / 2);
  await expect(message).toHaveCount(0);
  await expect(dialog.getByRole("textbox").first()).toHaveValue("Tri des tickets");
  quiet.length = 0;
});

test("shares a project: the field comes first, quick changes all stay", async ({ page }) => {
  const made = await page.request.post("/api/projects", { data: { name: "Partage rapide", description: "" } });
  const { id } = await made.json();
  for (const name of ["lea.partage", "max.partage"]) {
    await page.request.post("/api/admin/users", { data: { username: name, password: "une autre phrase fictive", role: "user" } });
  }
  await page.goto(`/#/projects/${id}`);
  await page.getByRole("button", { name: "Partager" }).click();
  const dialog = page.getByRole("dialog");
  const person = dialog.getByLabel("Identifiant d'un collègue");
  await expect(person).toBeFocused();
  for (const name of ["lea.partage", "max.partage"]) {
    await person.fill(name);
    await person.press("Enter");
    await expect(page.locator(".toast", { hasText: `${name} a accès au projet` })).toBeVisible();
  }
  await person.fill("LEA.partage");
  await person.press("Enter");
  await expect(dialog.getByText("LEA.partage a déjà accès.")).toBeVisible();
  await dialog.getByLabel("lea.partage", { exact: true }).selectOption("edit");
  await dialog.getByLabel("max.partage", { exact: true }).selectOption("edit");
  await expect
    .poll(async () => (await (await page.request.get(`/api/projects/${id}/members`)).json()).members.map((member: { role: string }) => member.role))
    .toEqual(["edit", "edit"]);
  expect((await page.request.delete(`/api/projects/${id}`)).ok()).toBe(true);
  for (const name of ["lea.partage", "max.partage"]) await page.request.delete(`/api/admin/users/${name}`);
});

test("a broken address opens the application, a conversation that is gone only says so", async ({ page, quiet }) => {
  await page.goto("/#/%E0%A4%A");
  await expect(page.getByRole("heading", { name: "Écrivez normalement.", exact: true })).toBeVisible();
  await page.goto("/#/c/999999");
  await expect(page.getByText("Cette conversation n'existe plus.")).toBeVisible();
  await expect(page.locator("main header").getByRole("button")).toHaveCount(0);
  // The 404 is what is tested here.
  quiet.length = 0;
});

test("a floating panel follows its button while the page scrolls", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 420 });
  await page.goto("/#/");
  await page.getByRole("link", { name: "VPN en panne au bureau de Lyon" }).click();
  const value = page.locator("main article .tk").last();
  await value.click();
  const card = page.locator(".card[popover]");
  await expect(card).toBeVisible();
  const apart = () =>
    page.evaluate(() => {
      const panel = document.querySelector(".card[popover]")!.getBoundingClientRect();
      const anchors = [...document.querySelectorAll("main article .tk")].at(-1)!.getBoundingClientRect();
      return Math.min(Math.abs(panel.top - anchors.bottom), Math.abs(anchors.top - panel.bottom));
    });
  const before = await apart();
  await page.locator("main .scroll").evaluate((node) => node.scrollBy(0, -40));
  await expect.poll(apart).toBeLessThanOrEqual(Math.max(before, 8) + 1);
});

test("a page that cannot load offers to start again", async ({ page, quiet }) => {
  await page.goto("/#/");
  await page.route(/TermsPage/, (route) => route.abort());
  await page.getByRole("link", { name: "Termes protégés" }).click();
  await expect(page.getByText("Cette page n'a pas pu se charger.")).toBeVisible();
  await page.unroute(/TermsPage/);
  await page.getByRole("button", { name: "Recharger" }).click();
  await expect(page.getByRole("heading", { name: "Termes protégés" })).toBeVisible();
  quiet.length = 0;
});

test("a tab left open shows what was written elsewhere once it is looked at again", async ({ page }) => {
  await page.goto("/#/");
  await expect(page.getByRole("link", { name: "VPN en panne au bureau de Lyon" })).toBeVisible();
  const title = `Écrit ailleurs ${Date.now()}`;
  await page.request.post("/api/conversations", { data: { title } });
  await expect(page.getByRole("link", { name: title })).toHaveCount(0);
  await page.evaluate(() => document.dispatchEvent(new Event("visibilitychange")));
  await expect(page.getByRole("link", { name: title })).toBeVisible();
});
