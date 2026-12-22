import type { Locator, Page } from "@playwright/test";
import { expect, test } from "./support";

/** A floating panel is as tall as its content, and stays inside the window. */
async function expectFitted(panel: Locator): Promise<void> {
  await expect(panel).toBeVisible();
  const box = await panel.evaluate((node) => {
    const { top, bottom, left, right, height } = node.getBoundingClientRect();
    const style = getComputedStyle(node);
    const last = node.lastElementChild!.getBoundingClientRect();
    const empty = bottom - last.bottom - parseFloat(style.paddingBottom) - parseFloat(style.borderBottomWidth);
    return { top, bottom, left, right, height, empty, width: innerWidth, window: innerHeight };
  });
  expect(box.empty).toBeLessThan(2);
  expect(box.height).toBeLessThan(box.window * 0.8);
  expect(box.top).toBeGreaterThanOrEqual(0);
  expect(box.left).toBeGreaterThanOrEqual(0);
  expect(box.bottom).toBeLessThanOrEqual(box.window);
  expect(box.right).toBeLessThanOrEqual(box.width);
}

const card = (page: Page) => page.locator(".card[popover]");

test("the token card fits its content on the home screen", async ({ page }) => {
  await page.goto("/#/");
  const values = page.locator("main figure .tk");
  await expect(values).toHaveCount(3);
  for (let index = 0; index < 3; index++) {
    await expect(async () => {
      await values.nth(index).click();
      await expect(card(page)).toBeVisible({ timeout: 500 });
    }).toPass();
    await expectFitted(card(page));
    await page.keyboard.press("Escape");
    await expect(card(page)).toHaveCount(0);
  }
});

for (const [place, corner] of Object.entries({
  top: { top: "4px", left: "40px" },
  bottom: { bottom: "4px", left: "40px" },
  "right edge": { top: "45%", right: "4px" },
})) {
  test(`the token card fits next to a value at the ${place}`, async ({ page }) => {
    await page.goto("/#/");
    const value = page.locator("main figure .tk").first();
    await value.waitFor();
    // Moved by hand: no conversation puts a value exactly there every time.
    await value.evaluate((node, style) => Object.assign((node as HTMLElement).style, { position: "fixed", zIndex: "9" }, style), corner);
    await expect(async () => {
      await value.click({ force: true });
      await expect(card(page)).toBeVisible({ timeout: 500 });
    }).toPass();
    await expectFitted(card(page));
  });
}

test("menus, the model list and dialogs fit their content", async ({ page }) => {
  await page.goto("/#/");
  await page.locator("form.composer button[aria-haspopup]").first().click();
  await expectFitted(page.locator(".panel[popover]"));

  await page.goto("/#/admin/users");
  await page.getByRole("button", { name: /^Plus d'actions/ }).last().click();
  await expectFitted(page.locator(".menu[popover]"));
  await page.keyboard.press("Escape");

  await page.goto("/#/settings/keys");
  await page.getByRole("button", { name: "Créer une clé" }).click();
  await expectFitted(page.getByRole("dialog"));
});
