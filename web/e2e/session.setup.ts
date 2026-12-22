import { expect, test } from "@playwright/test";

/** Signs in once through the real form, for every other test. */
test("sign in", async ({ page }) => {
  const { SEED_USER, SEED_PASSWORD } = process.env;
  if (!SEED_USER || !SEED_PASSWORD) throw new Error("SEED_USER and SEED_PASSWORD are required");
  await page.goto("/");
  await page.getByLabel("Identifiant").fill(SEED_USER);
  await page.getByLabel("Mot de passe", { exact: true }).fill("not the password");
  await page.getByRole("button", { name: "Se connecter" }).click();
  await expect(page.getByText("Identifiant ou mot de passe incorrect.")).toBeVisible();

  await page.getByLabel("Mot de passe", { exact: true }).fill(SEED_PASSWORD);
  await page.getByRole("button", { name: "Se connecter" }).click();
  await expect(page.getByRole("heading", { name: "Écrivez normalement.", exact: true })).toBeVisible();
  await page.context().storageState({ path: "test-results/session.json" });
});
