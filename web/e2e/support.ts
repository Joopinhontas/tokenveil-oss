import { test as base, expect, type BrowserContext, type Page } from "@playwright/test";

/** A test fails when the page logs an error. */
export const test = base.extend<{ quiet: string[] }>({
  quiet: [
    async ({ page }, use) => {
      const errors: string[] = [];
      page.on("pageerror", (error) => errors.push(error.message));
      page.on("console", (message) => {
        if (message.type() !== "error") return;
        errors.push(`${message.text()} ${message.location().url}`);
      });
      await use(errors);
      expect(errors).toEqual([]);
    },
    { auto: true },
  ],
});
export { expect };

export const field = (page: Page) => page.getByRole("textbox", { name: "Votre message" });
export const send = (page: Page) => page.getByRole("button", { name: "Envoyer masqué" });
export const masked = (page: Page, count: number) => page.getByText(`${count} valeurs masquées`, { exact: true });

/** Opens a page of the labelled demonstration, where the server is simulated. */
export async function openDemo(page: Page, hash: string): Promise<void> {
  await page.goto("/#/demo");
  await expect(page.getByText("Démonstration.", { exact: false }).first()).toBeVisible();
  await page.goto(`/${hash}`);
}

/**
 * Signs a colleague in from a computer of their own, as behind a reverse proxy. The server takes 20 sign-ins in
 * 15 minutes from one address, less than these tests need together.
 */
export async function enter(context: BrowserContext, username: string, password: string): Promise<void> {
  const part = () => 1 + Math.floor(Math.random() * 254);
  const headers = { "x-forwarded-for": `198.18.${part()}.${part()}` };
  expect((await context.request.post("/api/login", { data: { username, password }, headers })).ok()).toBe(true);
}
