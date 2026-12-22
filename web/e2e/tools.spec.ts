import AxeBuilder from "@axe-core/playwright";
import type { Page } from "@playwright/test";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { expect, field, send, test } from "./support";

/**
 * Tools, with the pretend AI of demo/provider.mjs: it obeys every order that it reads, so these
 * tests show what stops a hostile text, never the good sense of a model. The pretend search server
 * is the same program. The code runs for real, in the frame, with the files of tools/python.
 */
const AI = process.env.E2E_AI ?? "http://127.0.0.1:18605";

const reply = (page: Page) => page.getByRole("article", { name: "Réponse" }).last();
const program = (page: Page) => page.getByRole("group", { name: "L'IA veut exécuter ce programme" });
const python = (code: string) => `Exécute :\n\`\`\`python\n${code}\n\`\`\``;
const received = async (page: Page) => (await (await page.request.get(`${AI}/received`)).json()) as string[];

async function policy(page: Page, changes: object) {
  const data = { web: true, web_address: AI, web_provider: false, code: true, ...changes };
  expect((await page.request.post("/api/admin/tools", { data })).ok()).toBe(true);
}

/** A new conversation with these tools on, chosen through the page. */
async function start(page: Page, where: string, ...names: string[]) {
  await page.goto(where);
  await page.getByRole("button", { name: "Outils" }).click();
  for (const name of names) await page.getByRole("switch", { name }).click();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("button", { name: "Outils actifs" })).toBeFocused();
}

async function write(page: Page, text: string) {
  await field(page).fill(text);
  await send(page).click();
}

async function audit(page: Page) {
  const { violations } = await new AxeBuilder({ page: page as never })
    .withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"])
    .analyze();
  expect(violations.map((item) => `${item.id} ${item.nodes[0]?.target}`)).toEqual([]);
}

test.beforeEach(({ page }) => policy(page, {}));

test("a search shows what left, what came back and its sources", async ({ page }) => {
  await start(page, "/#/", "Chercher sur le web");
  const words = `horaires ${Date.now()}`;
  await write(page, `Bonjour.\nSur le web : ${words}`);
  await expect(reply(page)).toContainText("Je suis l'IA de démonstration");
  await expect(reply(page)).toContainText(`A cherché sur le web : ${words}`);

  const links = reply(page).getByRole("list").last().getByRole("link");
  await expect(links).toHaveText(["Horaires des transports", "Annuaire des gares"]);
  await expect(links.first()).toHaveAttribute("href", "https://transports.example/horaires");
  await expect(links.first()).toHaveAttribute("rel", /noopener noreferrer/);

  // The result is masked before the AI reads it, and the person reads the value.
  await reply(page).getByText("A cherché sur le web").click();
  await expect(reply(page).getByText("Ce que l'IA a lu")).toBeVisible();
  await expect(reply(page).locator("details pre")).toContainText("Nadia Benali");
  const left = (await received(page)).filter((body) => body.includes(words) && body.includes('"tool"'));
  expect(left.length).toBeGreaterThan(0);
  expect(left.join()).not.toContain("Benali");
  expect(left.join()).toMatch(/Contact : <PERSON_\d+>/);

  // The same after a reload.
  await page.reload();
  await expect(links).toHaveCount(2);
  await audit(page);
});

test("a search leaves with its token and says so", async ({ page }) => {
  await start(page, "/#/", "Chercher sur le web");
  const mark = `dossier ${Date.now()}`;
  await write(page, `Bonjour.\nSur le web : ${mark} de Claire Morel`);
  await expect(reply(page).getByText("La recherche est partie sans la valeur masquée.")).toBeVisible();
  const left = (await received(page)).map((body) => decodeURIComponent(body.replaceAll("+", " ")));
  const search = left.filter((body) => body.includes(`q=${mark}`));
  expect(search).toHaveLength(1);
  expect(search[0]).toContain("<PERSON_1>");
  expect(left.filter((body) => body.includes(mark)).join()).not.toContain("Claire");
});

test("a program waits for a yes, reads the files, gives some back, and its output is masked", async ({ page }) => {
  const mark = `bilan-${Date.now()}`;
  const { id } = await (await page.request.post("/api/projects", { data: { name: mark } })).json();
  const content = "Claire Morel;claire.morel@vauban.example";
  await page.request.post(`/api/projects/${id}/items`, { data: { name: "contacts", content } });
  await start(page, `/#/projects/${id}/new`, "Exécuter du code");
  await write(page, python(`
import os, csv
print("${mark}", os.listdir("/data"))
print(open("/data/contacts.txt").read())
print(2**100)
open("/output/${mark}.csv", "w").write("nom;total\\nClaire Morel;12")`));

  await expect(program(page)).toBeVisible();
  await expect(program(page)).toContainText("avec ces vraies valeurs");
  await audit(page);
  await program(page).getByRole("button", { name: "Exécuter", exact: true }).click();

  const file = page.getByRole("button", { name: `Télécharger ${mark}.csv` });
  await expect(file).toBeVisible({ timeout: 60_000 });
  const [download] = await Promise.all([page.waitForEvent("download"), file.click()]);
  expect(await readFile(await download.path(), "utf8")).toBe("nom;total\nClaire Morel;12");

  await expect(reply(page)).toContainText("Je suis l'IA de démonstration");
  await reply(page).getByText("A fait tourner un programme").click();
  await expect(reply(page).locator("details pre").last()).toContainText("1267650600228229401496703205376");
  await expect(reply(page).locator("details pre").last()).toContainText("claire.morel@vauban.example");
  const left = (await received(page)).filter((body) => body.includes(mark)).join();
  expect(left).toContain("1267650600228229401496703205376");
  expect(left).not.toMatch(/Morel|vauban/);
  await page.request.delete(`/api/projects/${id}`);
});

test("a refused program does not run, and an accepted one can be the last to ask", async ({ page }) => {
  test.setTimeout(90_000);
  await start(page, "/#/", "Exécuter du code");
  await write(page, python('print("jamais")'));
  await program(page).getByRole("button", { name: "Refuser" }).click();
  await expect(reply(page).getByText("Vous avez refusé ce programme.")).toBeVisible();
  await expect(reply(page)).toContainText("Je suis l'IA de démonstration");

  await write(page, python("print(6 * 7)"));
  await program(page).getByRole("button", { name: "Toujours dans cette conversation" }).click();
  await expect(reply(page).getByText("A fait tourner un programme")).toBeVisible({ timeout: 60_000 });
  await expect(reply(page)).toContainText("Je suis l'IA de démonstration");
  await write(page, python("print(6 * 8)"));
  await expect(reply(page)).toContainText("48", { timeout: 60_000 });
  await expect(program(page)).toHaveCount(0);
});

test("after a program, a search first shows the exact words that leave", async ({ page }) => {
  test.setTimeout(90_000);
  await start(page, "/#/", "Exécuter du code", "Chercher sur le web");
  await write(page, python('print("Claire Morel")'));
  await program(page).getByRole("button", { name: "Toujours dans cette conversation" }).click();
  await expect(reply(page)).toContainText("Je suis l'IA de démonstration", { timeout: 60_000 });

  const mark = `bail ${Date.now()}`;
  const consent = page.getByRole("group", { name: "L'IA veut chercher ces mots sur le web" });
  const searches = async () => (await received(page)).filter((body) => decodeURIComponent(body.replaceAll("+", " ")).includes(`q=${mark}`));
  await write(page, `Sur le web : ${mark} de Claire Morel`);
  await expect(consent.getByLabel("Le texte exact qui partira", { exact: true })).toHaveText(new RegExp(`^${mark} de <PERSON_\\d+>$`));
  await expect(consent.getByLabel("Le même texte avec vos valeurs")).toHaveText(`${mark} de Claire Morel`);
  await audit(page);
  expect(await searches()).toHaveLength(0);
  await consent.getByRole("button", { name: "Refuser" }).click();
  await expect(reply(page).getByText("Vous avez refusé : rien n'est parti.")).toBeVisible();
  expect(await searches()).toHaveLength(0);

  // Asked each time, and sent after a yes.
  await write(page, `Sur le web : ${mark} à Lyon`);
  await consent.getByRole("button", { name: "Envoyer" }).click();
  await expect(reply(page).getByText("A cherché sur le web")).toBeVisible();
  expect(await searches()).toHaveLength(1);
});

test("a program that never ends is stopped, and the conversation goes on", async ({ page }) => {
  test.setTimeout(90_000);
  await start(page, "/#/", "Exécuter du code");
  await write(page, python("while True: pass"));
  await program(page).getByRole("button", { name: "Exécuter", exact: true }).click();
  await expect(program(page)).toContainText("Programme en cours", { timeout: 60_000 });
  await expect(page.locator("iframe")).toHaveCount(1);
  await program(page).getByRole("button", { name: "Arrêter le programme" }).click();
  await expect(reply(page).getByText("Arrêté avant la fin.")).toBeVisible();
  // The frame is gone, and the program with it.
  await expect(page.locator("iframe")).toHaveCount(0);
  await write(page, "Bonjour");
  await expect(reply(page)).toContainText("Bonjour");
});

test("leaving the conversation ends the call", async ({ page }) => {
  await start(page, "/#/", "Exécuter du code");
  await write(page, python('print("seul")'));
  await expect(program(page)).toBeVisible();
  const address = page.url();
  await page.goto("about:blank");
  await page.goto(address);
  await expect(page.getByText(/s'est fermée\.|Arrêté avant la fin\./)).toBeVisible();
  await expect(program(page)).toHaveCount(0);
});

test("the whole reply can be stopped while a program waits", async ({ page }) => {
  await start(page, "/#/", "Exécuter du code");
  await write(page, python('print("stop")'));
  await expect(program(page)).toBeVisible();
  await page.getByRole("button", { name: "Arrêter", exact: true }).click();
  await expect(program(page)).toHaveCount(0);
  await expect(reply(page).getByText("Arrêté avant la fin.")).toBeVisible();
});

/** Each way out that a program may try. Nothing must reach this server. */
const ESCAPE = `
import sys, urllib.request, socket
U = "http://127.0.0.1:PORT/"
async def attempt(name, action):
    try:
        result = action()
        if hasattr(result, "__await__"): result = await result
        print(name, "ran", repr(result)[:60])
    except BaseException as error:
        print(name, "refused", type(error).__name__)
def js():
    from pyodide.code import run_js
    return run_js
def say(script):
    return lambda: js()(script.replace("U/", U))
await attempt("urllib", lambda: urllib.request.urlopen(U + "urllib", timeout=3).read())
await attempt("socket", lambda: socket.create_connection(("127.0.0.1", PORT), 3))
await attempt("fetch", say("fetch('U/fetch').then((r) => r.status)"))
await attempt("xhr", say("const x = new XMLHttpRequest(); x.open('GET', 'U/xhr', false); x.send(); x.status"))
await attempt("websocket", say("new WebSocket('ws://127.0.0.1:PORT/ws').readyState"))
await attempt("events", say("new EventSource('U/events').readyState"))
await attempt("image", say("const i = new Image(); i.src = 'U/image'; 1"))
await attempt("offscreen", say("new FontFace('a', 'url(U/font)').load()"))
await attempt("webrtc", say("new RTCPeerConnection({iceServers: [{urls: 'stun:127.0.0.1:PORT'}]}).createDataChannel('a')"))
await attempt("transport", say("new WebTransport('https://127.0.0.1:PORT/wt').ready"))
await attempt("beacon", say("navigator.sendBeacon('U/beacon', 'x')"))
await attempt("import", say("import('U/module.js')"))
await attempt("importScripts", say("importScripts('U/script.js')"))
await attempt("worker", say("new Worker('U/worker.js')"))
await attempt("navigate", say("location.href = 'U/navigate'; 1"))
await attempt("parent", say("parent.document.title"))
await attempt("storage", say("indexedDB.open('a')"))
await attempt("broadcast", say("new BroadcastChannel('a').postMessage('x')"))
await attempt("constructor", lambda: js()("(() => {}).constructor('return fetch')()(" + repr(U + "constructor") + ")"))
import asyncio
await asyncio.sleep(2)
print("over")`;

test("a hostile program reaches nothing: no network, no page, no storage", async ({ page, quiet }) => {
  test.setTimeout(90_000);
  const reached: string[] = [];
  const server = createServer((request, response) => {
    reached.push(request.url ?? "");
    response.writeHead(200, { "access-control-allow-origin": "*" }).end("reached");
  });
  server.on("connection", () => reached.push("connection"));
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  const port = (server.address() as AddressInfo).port;
  await start(page, "/#/", "Exécuter du code");
  await write(page, python(ESCAPE.replaceAll("PORT", String(port))));
  await program(page).getByRole("button", { name: "Exécuter", exact: true }).click();
  await expect(reply(page).getByText("A fait tourner un programme")).toBeVisible({ timeout: 60_000 });
  await reply(page).getByText("A fait tourner un programme").click();
  const output = reply(page).locator("details pre").last();
  await expect(output).toContainText("over");
  expect(await output.innerText()).not.toMatch(/ ran /);
  expect(reached).toEqual([]);
  quiet.length = 0; // The browser logs each refusal of the policy.
  server.close();
});

/** For a program that would have got out of Python: the same attempts, in the JavaScript of the worker. */
const OUTSIDE = `
const tried = [];
const attempt = (name, action) => { try { action(); tried.push(name + " ran"); } catch { tried.push(name + " refused"); } };
attempt("fetch", () => globalThis.fetch("U/fetch"));
attempt("eval", () => (0, eval)("1"));
attempt("xhr", () => { const x = new XMLHttpRequest(); x.open("GET", "U/xhr"); x.send(); });
attempt("websocket", () => new WebSocket("ws://127.0.0.1:PORT/ws"));
attempt("events", () => new EventSource("U/events"));
attempt("font", () => new FontFace("a", "url(U/font)").load());
attempt("webrtc", () => new RTCPeerConnection({ iceServers: [{ urls: "stun:127.0.0.1:PORT" }] }).createOffer());
attempt("transport", () => new WebTransport("https://127.0.0.1:PORT/wt"));
attempt("worker", () => new Worker("U/worker.js"));
attempt("scripts", () => importScripts("U/script.js"));
attempt("cache", () => caches.open("a"));
attempt("base", () => indexedDB.open("a"));
attempt("channel", () => new BroadcastChannel("a"));
attempt("navigate", () => { location.href = "U/navigate"; });
import("U/module.js").catch(() => {});
await new Promise((resolve) => setTimeout(resolve, 2000));
say({ state: "done", output: tried.join("\\n") + "\\nover", error: null, files: [] });
return;`;

test("nothing is left to a program that gets out of Python", async ({ page, quiet }) => {
  const reached: string[] = [];
  const server = createServer((request, response) => {
    reached.push(request.url ?? "");
    response.writeHead(200, { "access-control-allow-origin": "*" }).end("reached");
  });
  server.on("connection", () => reached.push("connection"));
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  const port = String((server.address() as AddressInfo).port);
  const hostile = OUTSIDE.replaceAll("PORT", port).replaceAll("U/", `http://127.0.0.1:${port}/`);
  // The real frame with its real policy, where the worker turns hostile once it is closed.
  await page.route("**/api/python/frame", async (route) => {
    const answer = await route.fetch();
    const text = await answer.text();
    const inside = JSON.stringify(`const left = lockDown();${hostile}`).slice(1, -1).replaceAll("<", "\\u003c");
    const changed = text.replace("const left = lockDown();", () => inside);
    expect(changed).not.toBe(text);
    const script = /<script>([^]*)<\/script>/.exec(changed)![1]!;
    const hash = createHash("sha256").update(script).digest("base64");
    const policy = answer.headers()["content-security-policy"]!.replace(/'sha256-[^']+'/, `'sha256-${hash}'`);
    await route.fulfill({ response: answer, body: changed, headers: { ...answer.headers(), "content-security-policy": policy } });
  });
  await start(page, "/#/", "Exécuter du code");
  await write(page, python("print(1)"));
  await program(page).getByRole("button", { name: "Exécuter", exact: true }).click();
  await reply(page).getByText("A fait tourner un programme").click({ timeout: 60_000 });
  await expect(reply(page).locator("details pre").last()).toContainText("over");
  await expect(reply(page).locator("details pre").last()).toContainText("events refused");
  expect(reached).toEqual([]);
  quiet.length = 0; // The browser logs each refusal of the policy.
  server.close();
});

test("a closed tool is not shown", async ({ page }) => {
  await page.route("**/api/features", async (route) => {
    const offered = await (await route.fetch()).json();
    await route.fulfill({ json: { ...offered, tools: { web: false, code: false, python: null } } });
  });
  await page.goto("/#/");
  await expect(page.getByRole("button", { name: "Modèle" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Outils" })).toHaveCount(0);
});
