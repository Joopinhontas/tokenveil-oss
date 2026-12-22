import { beforeEach, describe, expect, it, vi } from "vitest";
import { setTransport } from "../src/lib/api/client";
import { Attachment, ComposerState } from "../src/lib/state/composer.svelte";
import { chats } from "../src/lib/state/chats.svelte";
import { Preview } from "../src/lib/state/preview.svelte";
import { session } from "../src/lib/state/session.svelte";

type Reply = Response | (() => Response | Promise<Response>);
const calls: { path: string; body: Record<string, unknown> }[] = [];
let routes: Record<string, Reply> = {};

const json = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status });
const sse = (...events: unknown[]) => new Response(events.map((event) => `data: ${JSON.stringify(event)}\n\n`).join(""));
const sent = () => calls.filter((call) => call.path.endsWith("/messages/stream"));

const TEXT = "Claire Morel ne joint plus 10.24.8.31";
const MASKED = "<PERSON_1> ne joint plus <IP_INTERNAL_1>";

beforeEach(() => {
  calls.length = 0;
  chats.list = [];
  chats.current = null;
  session.prefs = {};
  session.catalog = [{ provider: "openai", provider_label: "OpenAI", models: [{ id: "m1", label: "Modèle 1" }] }];
  session.choose({ provider: "openai", model: "m1", source: "personal" });
  routes = {
    "/anonymize-preview": () => json({ anonymized: MASKED }),
    "/api/conversations": () => json({ id: 7, title: "x" }),
    "/api/conversations/7": () => json({ ok: true }),
    "/messages/stream": () =>
      sse(
        { text: "Vérifie Claire Morel" },
        { done: true, text: "Vérifie Claire Morel.", text_anonymized: "Vérifie <PERSON_1>.", user_message_anonymized: MASKED },
      ),
  };
  setTransport(async (path, init) => {
    calls.push({ path, body: typeof init.body === "string" ? (JSON.parse(init.body) as Record<string, unknown>) : {} });
    const key = Object.keys(routes).find((route) => path === route) ?? Object.keys(routes).find((route) => path.endsWith(route));
    if (!key) return json({ detail: "" }, 404);
    const reply = routes[key]!;
    return typeof reply === "function" ? reply() : reply;
  });
});

function compose(text: string): ComposerState {
  const composer = new ComposerState(0, null);
  composer.text = text;
  return composer;
}

describe("sending", () => {
  it("checks the text, sends it, and shows the values again", async () => {
    const composer = compose(TEXT);
    await composer.send();
    expect(sent()).toHaveLength(1);
    expect(sent()[0]!.body).toEqual({ content: TEXT, anonymize: true, provider: "openai", model: "m1" });
    const [question, reply] = chats.current!.messages;
    expect(question!.masked).toBe(MASKED);
    expect(reply!.status).toBe("done");
    expect(reply!.real).toBe("Vérifie Claire Morel.");
    expect(reply!.count).toBe(1);
    expect(composer.text).toBe("");
  });

  it("never stores a real value in the title", async () => {
    await compose(TEXT).send();
    const title = String(calls.find((call) => call.path === "/api/conversations")!.body.title);
    expect(title).not.toMatch(/Claire|Morel|10\.24/);
  });

  it.each([
    ["the engine fails", () => json({ detail: "boom" }, 500)],
    ["the answer is not what was expected", () => json({ ok: true })],
    ["the server is unreachable", () => Promise.reject(new TypeError("network"))],
    ["there were too many requests", () => json({ detail: "" }, 429)],
  ])("sends nothing and keeps the text when %s", async (_, reply) => {
    routes["/anonymize-preview"] = reply;
    const composer = compose(TEXT);
    await composer.send();
    expect(sent()).toHaveLength(0);
    expect(calls.some((call) => call.path === "/api/conversations")).toBe(false);
    expect(composer.text).toBe(TEXT);
  });

  it("sends nothing when the text changed during the check", async () => {
    let finish = () => {};
    routes["/anonymize-preview"] = () => new Promise((resolve) => (finish = () => resolve(json({ anonymized: MASKED }))));
    const composer = compose(TEXT);
    const sending = composer.send();
    await vi.waitFor(() => expect(calls).toHaveLength(1));
    composer.text = `${TEXT} et 10.24.8.32`;
    finish();
    await sending;
    expect(sent()).toHaveLength(0);
  });

  it("gives the text back when the server refuses the message", async () => {
    routes["/messages/stream"] = () => json({ detail: "Aucun compte" }, 400);
    const composer = compose(TEXT);
    await composer.send();
    expect(composer.text).toBe(TEXT);
    expect(composer.blocked).toBe(true);
    expect(chats.list).toHaveLength(0);
  });

  it("says that the message left when only the reply failed", async () => {
    routes["/messages/stream"] = () => sse({ text: "Vér" }, { error: "quota" });
    const composer = compose(TEXT);
    await composer.send();
    expect(chats.current!.messages[1]!.status).toBe("no-reply");
    expect(composer.text).toBe("");
  });

  it("sends a message again without losing what was being written since", async () => {
    const composer = compose("Et aussi Hugo Lefèvre");
    await composer.resend(TEXT, true);
    expect(sent()[0]!.body).toMatchObject({ content: TEXT, anonymize: false });
    expect(composer.text).toBe("Et aussi Hugo Lefèvre");
    expect(composer.bare).toBe(false);
  });

  it("keeps both texts when the message sent again is refused", async () => {
    routes["/messages/stream"] = () => json({ detail: "" }, 503);
    const composer = compose("Et aussi Hugo Lefèvre");
    await composer.resend(TEXT, false);
    expect(composer.text).toBe(TEXT);
    routes["/messages/stream"] = () => sse({ done: true, text: "ok", text_anonymized: "ok", user_message_anonymized: MASKED });
    await composer.send();
    expect(composer.text).toBe("Et aussi Hugo Lefèvre");
  });

  it("knows, after the page was loaded again, that a message got no reply", async () => {
    const line = (role: string) => ({ role, content: TEXT, anonymized_content: MASKED, created_at: 1, provider: null, model: null });
    routes["/messages"] = () => json([line("user")]);
    await chats.open(7).load();
    expect(chats.current!.unanswered).toBe(chats.current!.messages[0]);
    routes["/messages"] = () => json([line("user"), line("assistant")]);
    await chats.current!.load();
    expect(chats.current!.unanswered).toBeNull();
  });

  it("asks before the page closes on a text that was not sent", async () => {
    const { onbeforeunload } = await import("../src/lib/state/unsaved");
    const { composerFor } = await import("../src/lib/state/composer.svelte");
    const asks = () => {
      const event = new Event("beforeunload", { cancelable: true });
      onbeforeunload(event as BeforeUnloadEvent);
      return event.defaultPrevented;
    };
    expect(asks()).toBe(false);
    composerFor(0).text = TEXT;
    expect(asks()).toBe(true);
    composerFor(0).text = "";
    expect(asks()).toBe(false);
  });

  it("waits for the files to be read", () => {
    const composer = compose(TEXT);
    composer.attachments = [new Attachment(new File(["x"], "note.txt"))];
    expect(composer.canSend).toBe(false);
  });
});

describe("leaving while a reply is written", () => {
  it("finds the reply again, still being written, then complete", async () => {
    let write: ReadableStreamDefaultController<Uint8Array>;
    const say = (event: unknown) => write.enqueue(new TextEncoder().encode(`data: ${JSON.stringify(event)}\n\n`));
    routes["/messages/stream"] = () => new Response(new ReadableStream({ start: (controller) => void (write = controller) }));
    routes["/api/conversations/8/messages"] = () => json([]);
    const sending = compose(TEXT).send();
    await vi.waitFor(() => expect(sent()).toHaveLength(1));
    const thread = chats.current!;
    say({ text: "Vérifie" });

    chats.open(8);
    expect(chats.current).not.toBe(thread);
    expect(chats.open(7)).toBe(thread);
    expect(thread.busy).toBe(true);
    chats.close();

    say({ done: true, text: "Vérifie tout.", text_anonymized: "Vérifie tout.", user_message_anonymized: MASKED });
    write!.close();
    await sending;
    expect(thread.messages.at(-1)!.real).toBe("Vérifie tout.");
    // Complete, the server has it: it is read like any other.
    expect(chats.open(7)).not.toBe(thread);
  });
});

describe("Preview", () => {
  it("only keeps the answer to the last text", async () => {
    const answers: ((value: Response) => void)[] = [];
    routes["/anonymize-preview"] = () => new Promise((resolve) => answers.push(resolve));
    const preview = new Preview();
    const none = new Map<string, string>();
    const first = preview.run(0, "Claire", none);
    const second = preview.run(0, "Claire Morel", none);
    answers[1]!(json({ anonymized: "<PERSON_1>" }));
    answers[0]!(json({ anonymized: "Claire" }));
    expect(await first).toBe(false);
    expect(await second).toBe(true);
    expect(preview.masked).toBe("<PERSON_1>");
  });

  it("stays under the limit of the server while typing", async () => {
    vi.useFakeTimers();
    const preview = new Preview();
    for (let i = 0; i < 60; i++) {
      preview.schedule(0, `texte ${i}`, new Map());
      await vi.advanceTimersByTimeAsync(500);
    }
    vi.useRealTimers();
    expect(calls.length).toBeLessThanOrEqual(24);
  });
});

describe("choice of a contract", () => {
  it("never moves to the other contract by itself", () => {
    session.catalog = [{ provider: "openai", provider_label: "OpenAI", models: [{ id: "m1", label: "M", source: "personal" }] }];
    session.choose({ provider: "openai", model: "m1", source: "company" });
    expect(session.choice).toBeNull();
  });
});
