import AxeBuilder from "@axe-core/playwright";
import type { Page } from "@playwright/test";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { expect, field, send, test } from "./support";

/** Files joined to a message of a plain conversation, with the real engine, real Office files and the pretend AI. */
const AI = process.env.E2E_AI ?? "http://127.0.0.1:18605";
const SAMPLES = join(import.meta.dirname, "../../crates/tv-docs/tests/files/office");
const WORD = "01-entetes-notes-commentaires.docx";
const PDF = "03-entetes.pdf";

const sample = (name: string) => readFile(join(SAMPLES, name));
const picker = (page: Page) => page.locator("form.composer input[type=file]");
const reply = (page: Page) => page.getByRole("article", { name: "Réponse" }).last();
/** Every request the pretend AI got. */
const received = async (page: Page) => (await (await page.request.get(`${AI}/received`)).json()) as string[];

test("a PDF and a Word file join a message, leave masked, and the reply comes back whole", async ({ page }) => {
  const manifest = JSON.parse((await sample("manifest.json")).toString()) as Record<string, Record<string, string>>;
  const names = [...Object.values(manifest[WORD]!), ...Object.values(manifest[PDF]!)];

  await page.goto("/#/");
  await expect(page.getByRole("button", { name: "Joindre un fichier" })).toBeVisible();
  await picker(page).setInputFiles([
    { name: "Contrat Aubrac.docx", mimeType: "application/vnd.openxmlformats-officedocument.wordprocessingml.document", buffer: await sample(WORD) },
    { name: "Contrat Aubrac.pdf", mimeType: "application/pdf", buffer: await sample(PDF) },
  ]);
  const chips = page.locator("form.composer .files");
  await expect(chips.getByText(/^\d+ mots$/)).toHaveCount(2);
  await field(page).fill("Compare ces deux versions du contrat.");

  // What the AI will receive is shown before anything leaves, masked like a typed text.
  const outgoing = page.locator("form.composer .outgoing");
  await expect(outgoing).toContainText("L'IA recevra");
  await outgoing.getByRole("button", { name: "Tout afficher" }).click();
  await expect(outgoing).toContainText("[Document joint (DOCX)]");
  await expect(outgoing).toContainText("[Document joint (PDF)]");
  // Each chip keeps the typed value hidden for its card (`.tk-real`): what is shown is everything else.
  const shown = await outgoing.evaluate((node) => {
    const copy = node.cloneNode(true) as HTMLElement;
    copy.querySelectorAll(".tk-real").forEach((part) => part.remove());
    return copy.textContent ?? "";
  });
  for (const name of names) for (const word of name.split(" ")) expect(shown).not.toContain(word);
  await expect(page.locator("form.composer").getByText(/^\d+ valeurs masquées$/)).toBeVisible();
  const { violations } = await new AxeBuilder({ page: page as never })
    .include("form.composer")
    .withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"])
    .analyze();
  expect(violations.map((item) => `${item.id} ${item.nodes[0]?.target}`)).toEqual([]);

  const request = page.waitForRequest(/messages\/stream$/);
  await send(page).click();
  const sent = (await request).postDataJSON() as { content: string; anonymize: boolean };
  expect(sent.anonymize).toBe(true);
  expect(sent.content).toMatch(/^Compare ces deux versions du contrat\.\n\n\[Document joint \(DOCX\)\]\n/);
  expect(sent.content).toContain("\n\n[Document joint (PDF)]\n");

  // The pretend AI repeats what it got: its reply comes back with the real names.
  await expect(reply(page)).toContainText("Je suis l'IA de démonstration");
  await expect(reply(page)).toContainText(manifest[WORD]!.body!);
  await expect(reply(page)).toContainText(manifest[PDF]!["second page"]!);
  await expect(page.locator("form.composer .files")).toHaveCount(0);

  // What the AI got: the two files, and not one value of them, in this request or any other.
  const all = await received(page);
  const got = all.filter((body) => body.includes("Compare ces deux versions du contrat.")).join("\n");
  expect(got).toContain("[Document joint (DOCX)]");
  expect(got).toContain("[Document joint (PDF)]");
  expect(got).toContain("<PERSON_");
  const left = names.flatMap((name) => name.split(" ")).filter((word) => all.some((body) => body.includes(word)));
  expect(left).toEqual([]);
});

test("what was not read in a file is said before sending", async ({ page }) => {
  await page.goto("/#/");
  await picker(page).setInputFiles({
    name: "Présentation.pptx",
    mimeType: "application/vnd.openxmlformats-officedocument.presentationml.presentation",
    buffer: await sample("14-presentation.pptx"),
  });
  const unread = page.getByRole("group", { name: "Pas lu dans les fichiers, donc pas envoyé" });
  await expect(unread).toContainText("Présentation.pptx\u00a0: ");
  await page.getByRole("button", { name: "Retirer Présentation.pptx" }).click();
  await expect(unread).toHaveCount(0);

  // A file the server does not read never leaves the page.
  await picker(page).setInputFiles({ name: "programme.exe", mimeType: "application/octet-stream", buffer: Buffer.from("MZ") });
  await expect(page.locator("form.composer .files")).toContainText("programme.exe");
  await expect(page.locator("form.composer .failed")).toBeVisible();
  await expect(send(page)).toBeDisabled();
});
