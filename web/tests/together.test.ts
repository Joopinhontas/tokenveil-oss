import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { setTransport } from "../src/lib/api/client";
import type { ApiMessage } from "../src/lib/api/types";
import { chats } from "../src/lib/state/chats.svelte";
import { ComposerState } from "../src/lib/state/composer.svelte";
import { session } from "../src/lib/state/session.svelte";
import { sentText, Thread } from "../src/lib/state/thread.svelte";

/** A line to the server that the test writes on. */
class Line {
  #controller!: ReadableStreamDefaultController<Uint8Array>;
  readonly response: Response;
  constructor(
    readonly path: string,
    signal: AbortSignal | null | undefined,
  ) {
    this.response = new Response(new ReadableStream<Uint8Array>({ start: (controller) => void (this.#controller = controller) }));
    signal?.addEventListener("abort", () => this.#controller.error(new Error("aborted")));
  }
  say(name: string, data: unknown): void {
    this.#controller.enqueue(new TextEncoder().encode(`event: ${name}\ndata: ${JSON.stringify(data)}\n\n`));
  }
  end(): void {
    this.#controller.close();
  }
}

const HEAD = { title: "VPN", author: "paul", project_id: 1, shared: true, joint: true, keeper: false };
const message = (id: number, role: "user" | "assistant", author: string, real: string, masked = real): ApiMessage => ({
  id, role, author, content: real, anonymized_content: masked, created_at: id, provider: null, model: null,
  author_anonymized: role === "user" ? "<PERSON_9>" : null,
});

let lines: Line[] = [];
let posts: { path: string; body: unknown }[] = [];
let stored: ApiMessage[] = [];
let refuse: Response | null = null;
let stop = () => {};

beforeEach(() => {
  vi.useFakeTimers();
  lines = [];
  posts = [];
  refuse = null;
  stored = [message(1, "user", "paul", "Claire Morel appelle", "<PERSON_1> appelle"), message(2, "assistant", "paul", "Bien.")];
  session.account = { username: "Camille", role: "user" } as never;
  session.catalog = [
    { provider: "claude", provider_label: "Claude", source: "personal", models: [{ id: "mine", label: "Mine" }] },
    { provider: "openai", provider_label: "OpenAI", source: "company", connection_id: 4, models: [{ id: "m1", label: "M1" }] },
  ];
  session.choose({ provider: "claude", model: "mine", source: "personal" });
  setTransport(async (path, init) => {
    if (path.includes("/events")) {
      if (refuse) return refuse.clone();
      const line = new Line(path, init.signal);
      lines.push(line);
      return line.response;
    }
    if (init.method === "POST") {
      posts.push({ path, body: JSON.parse(String(init.body ?? "null")) });
      if (path.endsWith("/anonymize-preview")) return new Response(JSON.stringify({ anonymized: "Bonjour" }));
      if (path.endsWith("/messages") && refuse) return refuse.clone();
      return new Response(JSON.stringify({ id: 3, user_message_anonymized: "Bonjour" }));
    }
    return new Response(JSON.stringify(path.endsWith("/messages") ? stored : []));
  });
});
afterEach(() => {
  stop();
  vi.useRealTimers();
});

const settle = () => vi.advanceTimersByTimeAsync(1);

async function open(): Promise<{ thread: Thread; line: Line }> {
  const thread = new Thread(7);
  chats.current = thread;
  chats.list = [];
  await thread.load();
  stop = thread.follow();
  await settle();
  lines[0]!.say("conversation", HEAD);
  lines[0]!.say("ready", {});
  await settle();
  return { thread, line: lines[0]! };
}
const texts = (thread: Thread) => thread.messages.map((item) => item.real);

describe("a conversation with several people", () => {
  it("receives a question, a reply as it is written, then the stored one in the same place", async () => {
    const { thread, line } = await open();
    expect(line.path).toContain("after=2");
    line.say("message", message(3, "user", "paul", "Et Claire Morel ?", "Et <PERSON_1> ?"));
    line.say("writing", { asker: "paul", question: 3, text: "Elle " });
    line.say("writing", { more: "va bien" });
    await settle();
    expect(texts(thread)).toEqual(["Claire Morel appelle", "Bien.", "Et Claire Morel ?", "Elle va bien"]);
    expect([thread.busy, thread.asker]).toEqual([true, "paul"]);
    const key = thread.messages[3]!.id;
    line.say("message", message(4, "assistant", "paul", "Elle va bien."));
    line.say("writing", null);
    await settle();
    expect(texts(thread).slice(3)).toEqual(["Elle va bien."]);
    expect([thread.messages[3]!.id, thread.busy]).toEqual([key, false]);
    expect(posts.filter((post) => post.path.endsWith("/read")).at(-1)!.body).toEqual({ up_to: 4 });
  });

  it("comes back after a cut where it was, without losing nor repeating", async () => {
    const { thread, line } = await open();
    line.say("message", message(3, "user", "paul", "Trois"));
    line.say("writing", { asker: "paul", question: 3, text: "Début" });
    await settle();
    line.end();
    await vi.advanceTimersByTimeAsync(300);
    expect(lines).toHaveLength(2);
    expect(lines[1]!.path).toContain("after=3");
    // Even a server that repeats itself changes nothing.
    lines[1]!.say("message", message(3, "user", "paul", "Trois"));
    lines[1]!.say("message", message(4, "assistant", "paul", "Début et fin"));
    lines[1]!.say("ready", {});
    await settle();
    expect(texts(thread)).toEqual(["Claire Morel appelle", "Bien.", "Trois", "Début et fin"]);
    expect(thread.busy).toBe(false);
  });

  it("gives a silent line up and opens another", async () => {
    const { thread } = await open();
    await vi.advanceTimersByTimeAsync(45_000);
    expect(thread.offline).toBe(true);
    await vi.advanceTimersByTimeAsync(300);
    expect(lines).toHaveLength(2);
  });

  it("keeps nothing on the page once the right is lost", async () => {
    const { thread, line } = await open();
    refuse = new Response("{}", { status: 404 });
    line.end();
    await vi.advanceTimersByTimeAsync(300);
    expect([thread.state, thread.messages.length, thread.values.size]).toEqual(["lost", 0, 0]);
    await vi.advanceTimersByTimeAsync(60_000);
    expect(lines).toHaveLength(1);
  });

  it("shows what the AI read, with the token of the author", async () => {
    const { thread } = await open();
    expect(sentText(thread.messages[0]!)).toBe("[From <PERSON_9>]\n<PERSON_1> appelle");
  });

  it("shows a failure after its question, once", async () => {
    const { thread, line } = await open();
    line.say("message", message(3, "user", "camille", "Trois"));
    line.say("failed", { error: "x", code: "unavailable" });
    line.say("failed", { error: "x", code: "unavailable" });
    await settle();
    expect(thread.messages.map((item) => item.status)).toEqual(["done", "done", "done", "no-reply"]);
  });
});

describe("writing with others", () => {
  async function compose() {
    const opened = await open();
    const composer = new ComposerState(7, null);
    composer.text = "Bonjour";
    composer.changed();
    return { ...opened, composer };
  }

  it("sends with the contract of the company, never the personal account, and waits for the message", async () => {
    const { thread, line, composer } = await compose();
    await composer.send();
    expect(posts.find((post) => post.path.endsWith("/messages"))!.body).toEqual({
      content: "Bonjour", anonymize: true, provider: "openai", model: "m1", source: "company", connection_id: 4, wait: false,
    });
    expect([composer.text, thread.messages.length]).toEqual(["", 2]);
    line.say("message", message(3, "user", "camille", "Bonjour"));
    await settle();
    expect(texts(thread).at(-1)).toBe("Bonjour");
  });

  it("cannot send when only a personal account is there", async () => {
    const { composer } = await compose();
    session.catalog = session.catalog.slice(0, 1);
    expect([composer.canSend, session.choice?.model]).toEqual([false, "mine"]);
  });

  it("refuses a message during a reply, keeps it, and stops saying so after", async () => {
    const { line, composer } = await compose();
    line.say("writing", { asker: "paul", question: 2, text: "..." });
    await settle();
    await composer.send();
    expect([composer.text, composer.blocked]).toEqual(["Bonjour", true]);
    expect(posts.some((post) => post.path.endsWith("/messages"))).toBe(false);
    line.say("writing", null);
    await settle();
    expect(composer.blocked).toBe(false);
  });

  it("keeps the text when the server refuses", async () => {
    const { composer } = await compose();
    refuse = new Response(JSON.stringify({ code: "reply_in_progress" }), { status: 409 });
    await composer.send();
    expect(composer.text).toBe("Bonjour");
    expect(composer.failure).toMatchObject({ code: "reply_in_progress" });
  });

  it("says that somebody is writing at most every 3 seconds", async () => {
    const { composer } = await compose();
    composer.changed();
    composer.changed();
    const said = () => posts.filter((post) => post.path.endsWith("/typing")).length;
    expect(said()).toBe(1);
    await vi.advanceTimersByTimeAsync(3_000);
    composer.changed();
    expect(said()).toBe(2);
  });
});
