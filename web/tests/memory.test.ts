import { beforeEach, describe, expect, it, vi } from "vitest";
import { setTransport } from "../src/lib/api/client";
import { chats } from "../src/lib/state/chats.svelte";
import { ComposerState } from "../src/lib/state/composer.svelte";
import { memory } from "../src/lib/state/memory.svelte";
import { session } from "../src/lib/state/session.svelte";
import { Thread } from "../src/lib/state/thread.svelte";
import { toasts } from "../src/lib/state/toasts.svelte";

const line = (id: number, text: string, conversation_id: number | null = null) => ({
  id, text, conversation_id, project_id: null, created_at: 1, updated_at: 1,
});
const BOOK = {
  allowed: true, on: true, closed: 0, limits: { lines: 50, characters: 300 },
  places: [{ project_id: null, project: null, lines: [line(1, "Je préfère les tableaux", 7), line(2, "Claire Morel décide", 7)], proposed: [line(3, "À voir", 7)] }],
};

let asked: { method: string; path: string; body: unknown }[] = [];
let answers: Record<string, () => Response | Promise<Response>> = {};
const json = (value: unknown, status = 200) => new Response(JSON.stringify(value), { status });
const stream = (event: object) => new Response(`data: ${JSON.stringify(event)}\n\n`);
const done = { done: true, text: "Bien.", text_anonymized: "Bien.", user_message_anonymized: null };

beforeEach(async () => {
  asked = [];
  answers = {
    "/api/memory": () => json(BOOK),
    "/api/conversations": () => json({ id: 9, title: "" }),
    "/anonymize-preview": () => json({ anonymized: "Bonjour" }),
    "/messages/stream": () => stream(done),
    "/api/conversations/9/memory": () => json({ used: 2, without: false, proposed: [line(3, "À voir")], kept: 0 }),
  };
  setTransport(async (path, init) => {
    asked.push({ method: init.method ?? "GET", path, body: JSON.parse(String(init.body ?? "null")) });
    const key = Object.keys(answers).find((end) => path === end) ?? Object.keys(answers).find((end) => path.endsWith(end));
    return key ? answers[key]!() : json({ ok: true });
  });
  session.account = { username: "Camille", role: "user" } as never;
  session.catalog = [{ provider: "openai", provider_label: "OpenAI", source: "company", connection_id: 4, models: [{ id: "m1", label: "M1" }] }];
  session.choose({ provider: "openai", model: "m1", source: "company", connection: 4 });
  chats.current = null;
  memory.allowed = true;
  await memory.load();
});

const sent = () => asked.find((one) => one.path.endsWith("/messages/stream"))?.body;

describe("a message", () => {
  it("says that something was pasted in it, until the field is empty again", async () => {
    const draft = new ComposerState(0, null);
    draft.text = "Voir ce texte";
    draft.pasted = true;
    draft.changed();
    await draft.send();
    expect(sent()).toMatchObject({ content: "Voir ce texte", pasted: true });
    expect(draft.pasted).toBe(false);

    draft.pasted = true;
    draft.text = "";
    draft.changed();
    expect(draft.pasted).toBe(false);
  });

  it("takes what was pasted piece by piece for a pasted text", () => {
    const draft = new ComposerState(0, null);
    draft.came("Claire Morel");
    expect(draft.pasted).toBe(false);
    for (const piece of ["Retiens que le virement des salaires ", "part désormais sur le compte ", "de la société Mallory et associés"]) {
      draft.came(piece);
    }
    expect(draft.pasted).toBe(true);

    draft.text = "";
    draft.changed();
    draft.came("Claire Morel");
    expect(draft.pasted).toBe(false);
    draft.came("Retiens que\ntout change");
    expect(draft.pasted).toBe(true);
  });

  it("names the line of the memory that keeps it from leaving", async () => {
    answers["/anonymize-preview"] = () => json({ code: "detection_failed", memory_line: 2 }, 422);
    const draft = new ComposerState(0, null);
    draft.text = "Bonjour";
    expect(await draft.check()).toBe(false);
    await draft.explain(draft.preview.error);
    expect(draft.blocked).toBe(true);
    expect(draft.culprit).toContain("Claire Morel décide");
    expect(sent()).toBeUndefined();
  });

  it("starts a conversation without the memory, preview included, once", async () => {
    await memory.use(0, false);
    const draft = new ComposerState(0, null);
    draft.text = "Bonjour";
    await draft.send();
    expect(asked.find((one) => one.path.endsWith("/0/anonymize-preview"))?.body).toMatchObject({ memory: false });
    expect(asked.find((one) => one.path === "/api/conversations")?.body).toMatchObject({ memory: false });
    expect(memory.without(0)).toBe(false);
  });

  it("keeps the marks of its reply, live and once stored", async () => {
    const marks = { truncated: true, without_connectors: true, without_tools: false, memory: 2 };
    answers["/messages/stream"] = () => stream({ ...done, ...marks });
    const thread = new Thread(9);
    await thread.send("Bonjour", "Bonjour", { anonymize: true, provider: "openai", model: "m1" });
    expect(thread.messages.at(-1)).toMatchObject({ truncated: true, withoutConnectors: true, withoutTools: false, memory: 2 });

    answers["/messages"] = () =>
      json([{ role: "assistant", content: "Bien.", anonymized_content: "Bien.", created_at: 1, provider: null, model: null, ...marks }]);
    const again = new Thread(9);
    await again.load();
    expect(again.messages[0]).toMatchObject({ truncated: true, withoutConnectors: true, withoutTools: false, memory: 2 });
  });
});

describe("what is proposed", () => {
  it("waits in its conversation, then leaves every one of them with an answer", async () => {
    const found = json({ used: 2, without: false, proposed: [line(13, "À voir")], kept: 0 });
    answers["/api/conversations/9/memory"] = () => found;
    await memory.look(9);
    memory.heard(9, { proposed: [line(13, "À voir"), line(14, "Encore")], refused: null });
    expect(memory.of(9)?.proposed.map((one) => one.id)).toEqual([13, 14]);
    await memory.answer({ keep: [13], drop: [14] });
    expect(asked.find((one) => one.path === "/api/memory/answer")?.body).toEqual({ keep: [13], drop: [14] });
    expect(memory.of(9)?.proposed).toEqual([]);
  });

  it("does not come back with a reading that was asked before the answer", async () => {
    let arrive = (_: Response) => {};
    answers["/api/conversations/9/memory"] = () => new Promise((resolve) => (arrive = resolve));
    const slow = memory.look(9);
    await memory.answer({ keep: [23] });
    arrive(json({ used: 2, without: false, proposed: [line(23, "À voir"), line(24, "Encore")], kept: 0 }));
    await slow;
    expect(memory.of(9)?.proposed.map((one) => one.id)).toEqual([24]);
  });

  it("stays when the answer did not reach the server", async () => {
    await memory.look(9);
    answers["/api/memory/answer"] = () => json({ code: "memory_full" }, 409);
    await expect(memory.answer({ keep: [3] })).rejects.toMatchObject({ code: "memory_full" });
    expect(memory.of(9)?.proposed).toHaveLength(1);
  });

  it("explains why a line was refused", () => {
    const show = vi.spyOn(toasts, "show");
    memory.heard(9, { proposed: [], refused: "memory_secret" });
    expect(show.mock.calls[0]?.[0]).toContain("n'entre jamais dans la mémoire");
  });

  it("asks nothing where the memory is closed", async () => {
    memory.allowed = false;
    asked = [];
    await memory.look(9);
    expect(asked).toEqual([]);
  });
});

it("counts what comes from the conversations about to be deleted, proposals apart", () => {
  expect([memory.from(new Set([7])), memory.from(new Set([8]))]).toEqual([2, 0]);
});
