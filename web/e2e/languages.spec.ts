import type { Browser, Page } from "@playwright/test";
import { de } from "../src/lib/i18n/de";
import { nl } from "../src/lib/i18n/nl";
import { enter, expect, test } from "./support";

/** The main screens, where German and Dutch, the longest languages, must still fit. */
const PAGES = [
  "#/", "#/projects", "#/projects/1", "#/share", "#/terms", "#/settings/general", "#/settings/models", "#/settings/keys",
  "#/settings/memory", "#/settings/coding", "#/admin/users", "#/admin/directory", "#/admin/contract", "#/admin/usage",
  "#/admin/entities", "#/admin/tools", "#/admin/connectors",
];

/** A colleague of their own: the language is a preference of the account, and other tests read French. */
async function newcomer(admin: Page, browser: Browser, baseURL: string, viewport: { width: number; height: number }, isMobile: boolean) {
  const username = `sprache.${Date.now()}.${Math.floor(Math.random() * 1000)}`;
  const password = "eine lange fiktive Passphrase";
  expect((await admin.request.post("/api/admin/users", { data: { username, password, role: "admin" } })).ok()).toBe(true);
  const context = await browser.newContext({
    baseURL, locale: "fr-FR", viewport, isMobile, hasTouch: isMobile, storageState: { cookies: [], origins: [] },
  });
  await enter(context, username, password);
  return context.newPage();
}

/** What sticks out of the screen, or is cut inside its own box without an ellipsis. */
function overflow(page: Page) {
  return page.evaluate(() =>
    [...document.querySelectorAll("body *")].flatMap((node) => {
      const box = node.getBoundingClientRect();
      // Read aloud only, or a field that scrolls what is typed in it.
      if (!box.width || node.closest("pre, .md-table, [inert], [aria-hidden=true], .sr-only, input, textarea, select")) return [];
      const style = getComputedStyle(node);
      if (style.visibility === "hidden" || (node.closest("nav") && innerWidth < 700)) return [];
      const out = box.right > innerWidth + 1;
      const clipped = !["visible", "auto", "scroll"].includes(style.overflowX) && style.textOverflow !== "ellipsis";
      const cut = clipped && node.children.length === 0 && node.scrollWidth > node.clientWidth + 1;
      if (!out && !cut) return [];
      const name = `${node.tagName.toLowerCase()}.${[...node.classList].join(".")}`;
      return [`${out ? "out" : "cut"} ${name} "${(node.textContent ?? "").trim().slice(0, 40)}"`];
    }),
  );
}

for (const [lang, words] of [["de", de], ["nl", nl]] as const) {
  test(`a person reads TokenVeil in ${lang}, on every main screen`, async ({ page, browser, baseURL, isMobile }) => {
    test.setTimeout(180_000);
    const viewport = isMobile ? { width: 390, height: 844 } : { width: 1280, height: 800 };
    const reader = await newcomer(page, browser, baseURL!, viewport, isMobile);

    await reader.goto("/#/settings/general");
    await reader.getByLabel("Langue").selectOption(lang);
    await expect(reader.getByRole("heading", { name: words.general.title, exact: true })).toBeVisible();
    await expect(reader.locator("html")).toHaveAttribute("lang", lang);
    // A choice of the account: it comes back after a reload.
    await reader.reload();
    await expect(reader.getByLabel(words.general.language)).toHaveValue(lang);

    await reader.goto("/#/");
    await reader.getByRole("textbox", { name: words.composer.label }).fill("Claire Morel, Lyon, 10.24.8.31.");
    const outgoing = reader.locator("form.composer .outgoing");
    await expect(outgoing).toContainText(words.composer.willReceive);
    await expect(outgoing.locator(".tk").first()).toBeVisible();
    await expect(outgoing).toContainText(`<PERSON_1> (${words.token.masked})`);

    const shots = process.env.E2E_SHOTS;
    const problems: string[] = [];
    for (const hash of PAGES) {
      if (hash !== "#/") await reader.goto(`/${hash}`);
      await reader.locator("main h1").first().waitFor();
      await reader.waitForTimeout(200);
      problems.push(...(await overflow(reader)).map((line) => `${hash} ${line}`));
      const name = hash.replace(/[#/]+/g, "-").replace(/^-|-$/g, "") || "chat";
      if (shots) await reader.screenshot({ path: `${shots}/${lang}-${isMobile ? "phone" : "desktop"}-${name}.png`, fullPage: true });
    }
    expect(problems).toEqual([]);
    await reader.context().close();
  });
}

test("the sign-in page speaks the language of the browser", async ({ browser, baseURL }) => {
  const context = await browser.newContext({ baseURL, locale: "de-DE", storageState: { cookies: [], origins: [] } });
  const stranger = await context.newPage();
  await stranger.goto("/");
  await expect(stranger.getByRole("button", { name: de.login.submit })).toBeVisible();
  await expect(stranger.locator("html")).toHaveAttribute("lang", "de");
  await context.close();
});
