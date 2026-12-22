import { expect, field, send, test } from "./support";

/** What a page left open shows to the next person. */

test("somebody else who signs in after an expired session finds nothing of the one before", async ({ page, quiet }) => {
  const stamp = Date.now();
  const other = { username: `jean.${stamp}`, password: "phrase de passe fictive" };
  expect((await page.request.post("/api/admin/users", { data: { ...other, role: "user" } })).ok()).toBe(true);
  const { id: project } = await (await page.request.post("/api/projects", { data: { name: `Secret ${stamp}` } })).json();

  await page.goto("/");
  await field(page).fill(`Rappeler Victor Delmas, dossier ${stamp}`);
  await send(page).click();
  await expect(page).toHaveURL(/#\/c\/\d+/);
  const chat = new URL(page.url()).hash;
  await expect(page.locator("article time").last()).toBeAttached();
  await field(page).fill(`Brouillon pour Hugo Lefèvre ${stamp}`);
  // Written on the start screen too, where the next person arrives.
  await page.goto("/#/");
  await field(page).fill(`Autre brouillon ${stamp}`);
  await page.goto(`/${chat}`);
  await expect(page.getByText("Victor Delmas").first()).toBeVisible();

  // The session expires, and the page learns it with its next request.
  const cookies = await page.context().cookies();
  await page.context().clearCookies();
  await field(page).fill(`Brouillon pour Hugo Lefèvre ${stamp}.`);
  await expect(page.getByRole("button", { name: "Se connecter" })).toBeVisible();
  expect(await page.title()).toBe("TokenVeil");

  // Anything of the first person that appears at any time is caught, a flash included.
  await page.evaluate(() => {
    const seen = () => sessionStorage.setItem("seen", (sessionStorage.getItem("seen") ?? "") + document.body.innerText + document.title);
    new MutationObserver(seen).observe(document, { subtree: true, childList: true, characterData: true });
  });
  await page.getByLabel("Identifiant").fill(other.username);
  await page.getByLabel("Mot de passe", { exact: true }).fill(other.password);
  await page.getByRole("button", { name: "Se connecter" }).click();
  await expect(field(page)).toBeVisible();
  await expect(field(page)).toHaveValue("");
  const seen = await page.evaluate(() => sessionStorage.getItem("seen") + document.body.innerText);
  for (const text of ["Victor Delmas", "Brouillon", "Secret"]) expect(seen, text).not.toContain(text);
  await page.goto(`/${chat}`);
  await expect(page.getByText("Cette conversation n'existe plus.")).toBeVisible();
  await expect(field(page)).toHaveCount(0);
  await page.goto("/#/projects");
  await expect(page.getByText(`Secret ${stamp}`)).toHaveCount(0);

  await page.context().clearCookies();
  await page.context().addCookies(cookies);
  await page.request.delete(`/api/projects/${project}`);
  await page.request.delete(`/api/${chat.replace("#/c/", "conversations/")}`);
  await page.request.delete(`/api/admin/users/${other.username}`);
  quiet.length = 0; // The browser logs the refusals.
});

test("the same person finds the draft again after an expired session", async ({ page, quiet }) => {
  await page.goto("/");
  await field(page).fill("Rappeler Claire Morel");
  const cookies = await page.context().cookies();
  await page.context().clearCookies();
  await field(page).fill("Rappeler Claire Morel demain");
  await page.getByLabel("Identifiant").fill(process.env.SEED_USER!);
  await page.getByLabel("Mot de passe", { exact: true }).fill(process.env.SEED_PASSWORD!);
  await page.getByRole("button", { name: "Se connecter" }).click();
  await expect(field(page)).toHaveValue("Rappeler Claire Morel demain");
  await page.context().clearCookies();
  await page.context().addCookies(cookies);
  quiet.length = 0;
});
