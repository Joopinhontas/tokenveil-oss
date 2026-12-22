import AxeBuilder from "@axe-core/playwright";
import type { Download, Page } from "@playwright/test";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { inflateRawSync } from "node:zlib";
import { expect, test } from "./support";

/** Files masked for an AI in another tab, with the real engine, real Office files and real downloads. */
const SAMPLES = join(import.meta.dirname, "../../crates/tv-docs/tests/files/office");
const sample = (name: string) => readFile(join(SAMPLES, name));
const WORD = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";

const main = (page: Page) => page.locator("main");
const choose = (page: Page) => page.locator("main input[type=file]").first();
const bring = (page: Page) => page.locator("main input[type=file]").last();

async function saved(page: Page, button: string): Promise<{ name: string; bytes: Buffer }> {
  const [download] = await Promise.all([page.waitForEvent("download"), page.getByRole("button", { name: button }).click()]);
  return { name: (download as Download).suggestedFilename(), bytes: await readFile(await download.path()) };
}

/** Everything in an archive, unpacked, from its table of contents. */
function unpacked(zip: Buffer): Map<string, string> {
  const parts = new Map<string, string>();
  const end = zip.lastIndexOf(Buffer.from([0x50, 0x4b, 5, 6]));
  let at = zip.readUInt32LE(end + 16);
  for (let left = zip.readUInt16LE(end + 10); left > 0; left--) {
    const [method, size] = [zip.readUInt16LE(at + 10), zip.readUInt32LE(at + 20)];
    const [name, extra, comment] = [zip.readUInt16LE(at + 28), zip.readUInt16LE(at + 30), zip.readUInt16LE(at + 32)];
    const local = zip.readUInt32LE(at + 42);
    const start = local + 30 + zip.readUInt16LE(local + 26) + zip.readUInt16LE(local + 28);
    const content = zip.subarray(start, start + size);
    parts.set(zip.toString("utf8", at + 46, at + 46 + name), (method ? inflateRawSync(content) : content).toString("utf8"));
    at += 46 + name + extra + comment;
  }
  return parts;
}

async function drop(page: Page, name: string, type: string, bytes: Buffer) {
  const data = await page.evaluateHandle(
    ([name, type, content]) => {
      const transfer = new DataTransfer();
      transfer.items.add(new File([Uint8Array.from(atob(content!), (c) => c.charCodeAt(0))], name!, { type }));
      return transfer;
    },
    [name, type, bytes.toString("base64")],
  );
  await page.dispatchEvent("main h1", "dragenter", { dataTransfer: data });
  await expect(page.getByText(/^Lâchez le fichier/)).toBeVisible();
  await page.dispatchEvent("main h1", "drop", { dataTransfer: data });
}

async function audit(page: Page) {
  const { violations } = await new AxeBuilder({ page: page as never })
    .withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"])
    .analyze();
  expect(violations.map((item) => `${item.id} ${item.nodes[0]?.target}`)).toEqual([]);
}

test("a Word file leaves masked and comes back whole: two gestures each way", async ({ page }) => {
  await page.goto("/#/share");
  await drop(page, "Contrat Aubrac.docx", WORD, await sample("01-entetes-notes-commentaires.docx"));

  // What was masked is shown before anything is taken.
  const preview = page.getByRole("region", { name: "Contenu de la copie masquée" });
  await expect(preview).toContainText("PERSON_1");
  for (const name of ["Aubrac", "Bertonnel", "Jaubertie"]) await expect(preview).not.toContainText(name);
  await expect(main(page)).toContainText("Personne× 10");
  await page.getByText("Une sorte de contenu retirée").click();
  await expect(main(page)).toContainText("Propriétés du fichier");
  await audit(page);

  const copy = await saved(page, "Télécharger la copie masquée");
  expect(copy.name).toBe("document-masque.docx");
  const manifest = JSON.parse((await sample("manifest.json")).toString()) as Record<string, Record<string, string>>;
  const names = Object.values(manifest["01-entetes-notes-commentaires.docx"]!).flatMap((name) => name.split(" "));
  const parts = unpacked(copy.bytes);
  expect(parts.size).toBeGreaterThan(8);
  for (const [part, content] of parts) {
    const text = `${part} ${content} ${content.replace(/<[^>]*>/g, "")}`;
    expect(names.filter((name) => text.includes(name)), part).toEqual([]);
  }

  // Looking at something else in between must not lose the way back.
  await page.goto("/#/terms");
  await page.goto("/#/share");
  await drop(page, "copie de l'IA.docx", WORD, copy.bytes);
  await expect(main(page)).toContainText("10 valeurs sont revenues.");
  await expect(main(page)).not.toContainText("ne sont pas revenues");
  await audit(page);
  const back = await saved(page, "Télécharger le fichier rétabli");
  expect(back.name).toBe("Contrat Aubrac.docx");
  const content = [...unpacked(back.bytes).values()].join();
  // Words cut by the layout, and authors, who are in an attribute.
  const whole = content.replace(/<[^>]*>/g, "") + content;
  for (const name of Object.values(manifest["01-entetes-notes-commentaires.docx"]!)) expect(whole).toContain(name);

  // The list says which file it was, and the way back is still open there.
  await page.getByRole("link", { name: "Échanges précédents" }).click();
  await expect(page.getByRole("listitem").filter({ hasText: "Contrat Aubrac.docx" }).first()).toBeVisible();
});

test("a text and a file of one exchange have the same tokens", async ({ page }) => {
  await page.goto("/#/share");
  await page.getByLabel("Écrivez ou collez votre texte", { exact: true }).fill("Compare avec le dossier de Karine Mouysset.");
  await page.getByRole("button", { name: "Masquer et copier" }).click();
  await expect(main(page)).toContainText("Version masquée copiée");
  await page.getByRole("button", { name: "Ajouter un texte ou un fichier" }).click();
  await choose(page).setInputFiles({ name: "liste.csv", mimeType: "text/csv", buffer: Buffer.from("client\nAline Castagnède\nKarine Mouysset\n") });
  await expect(main(page)).toContainText("Donnez le fichier et le texte masqués à votre IA");
  const copy = await saved(page, "Télécharger la copie masquée");
  expect(copy.bytes.toString()).toMatch(/^client\n<PERSON_[2-9]>\n<PERSON_1>\n$/);
});

test("says which values did not come back", async ({ page }) => {
  await page.goto("/#/share");
  await choose(page).setInputFiles({ name: "liste.csv", mimeType: "text/csv", buffer: Buffer.from("client\nAline Castagnède\nKarine Mouysset\n") });
  await saved(page, "Télécharger la copie masquée");
  await bring(page).setInputFiles({ name: "document-masque.csv", mimeType: "text/csv", buffer: Buffer.from("client\n<PERSON_1>\nK.\n<PERSON_8>\n") });
  const alert = page.getByRole("alert");
  await expect(alert.first()).toContainText("Une valeur n'est pas revenue");
  await expect(alert.first()).toContainText("<PERSON_2> Karine Mouysset");
  await expect(alert.last()).toContainText("Un jeton est inconnu");
  await audit(page);
  expect((await saved(page, "Télécharger le fichier rétabli")).bytes.toString()).toBe("client\nAline Castagnède\nK.\n<PERSON_8>\n");
});

test("a PDF gives its masked text and says why", async ({ page }) => {
  await page.goto("/#/share");
  await choose(page).setInputFiles(join(SAMPLES, "04-commentaires.pdf"));
  await expect(main(page)).toContainText("Ce format ne peut pas être réécrit sans risque");
  await expect(main(page)).toContainText("PERSON_1");
  await expect(main(page).locator(".veiled")).not.toContainText("Aubrac");
  await expect(page.getByRole("button", { name: "Télécharger la copie masquée" })).toHaveCount(0);
});

test("a file that cannot be copied safely says why, and nothing is offered", async ({ page, quiet }) => {
  await page.goto("/#/share");
  await page.route("**/api/mapping-share/file", (route) =>
    route.fulfill({ status: 400, json: { detail: "", code: "copy_incomplete", place: "master" } }),
  );
  await choose(page).setInputFiles(join(SAMPLES, "14-presentation.pptx"));
  await expect(page.getByRole("alert")).toContainText("dans le masque des diapositives");
  await page.unroute("**/api/mapping-share/file");
  await choose(page).setInputFiles({ name: "a.docx", mimeType: WORD, buffer: Buffer.from("not a file") });
  await expect(page.getByRole("alert")).toContainText("Ce fichier est abîmé.");
  await expect(page.getByRole("button", { name: "Télécharger la copie masquée" })).toHaveCount(0);
  quiet.length = 0;
});
