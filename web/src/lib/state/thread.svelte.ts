import { ApiError } from "../api/client";
import { conversations, projects, type OutgoingMessage } from "../api/endpoints";
import { SvelteMap } from "svelte/reactivity";
import type { ApiMessage, KnowledgeUsed, LiveEvent, ProviderId, ThreadHead, ToolStep } from "../api/types";
import { align, markKnown, pairsOf, type Segment } from "../tokens/align";
import { splitAttachments } from "../tokens/attachments";
import { countTokens, holdBackPartialToken, parseMasked } from "../tokens/parse";
import type { GivenFile } from "../tools/python";
import { memory as remembered } from "./memory.svelte";
import { Consent, Program } from "./programs.svelte";
import { tools } from "./tools.svelte";

export type MessageStatus =
  | "done"
  /** User message being sent, or reply being written. */
  | "pending"
  /** The provider was called but did not answer. */
  | "no-reply";

export class Message {
  status = $state<MessageStatus>("done");
  masked = $state("");
  segments = $state.raw<Segment[]>([]);
  error = $state.raw<unknown>(null);
  /** Documents of the project that the reply could read. */
  knowledge = $state.raw<KnowledgeUsed | null>(null);
  /** What was asked of the tools. */
  steps = $state.raw<ToolStep[]>([]);
  /** The model refused the tools and answered without them. */
  withoutTools = $state(false);
  /** The same for those of the connectors only. */
  withoutConnectors = $state(false);
  /** Lines of the memory of this person that the AI received. */
  memory = $state(0);
  /** Who wrote it, and the token that stood for this name. */
  author = "";
  authorMasked: string | null = null;
  truncated = $state(false);
  /** Place among the stored messages, 0 when this page did not learn it. A reply in progress follows its question. */
  order = 0;

  constructor(
    readonly id: number,
    readonly role: "user" | "assistant",
    readonly provider: ProviderId | null,
    readonly model: string | null,
    readonly createdAt: number,
    /** True when the person chose to send it unmasked. */
    readonly inClear = false,
  ) {}

  get count(): number {
    return countTokens(this.masked);
  }

  get real(): string {
    return this.segments.map((s) => (s.kind === "text" ? s.text : (s.value ?? s.token))).join("");
  }
}

/** What the AI read: in a conversation with several people, each message says whose it is. */
export function sentText(message: Message): string {
  return message.authorMasked ? `[From ${message.authorMasked}]\n${message.masked}` : message.masked;
}

/** A file that travelled with a message of this page. */
export interface SentFile {
  ext: string;
  text: string;
  file: File;
}

/** Documents of a project that a program receives. */
const PROJECT_FILES = 50;
/** Interval between two renderings of a reply that is being written. */
const FLUSH_MS = 60;

/** Coming back after a cut: at once, then less and less often. */
const RETRY = { first: 250, last: 30_000 };
/** The server says something every 15 seconds. Past this, the line is dead. */
const SILENCE = 45_000;
/** The server shows "is writing" for 6 seconds. */
const TYPING_EVERY = 3_000;

let nextId = 1;

/** One conversation: its messages and the value behind each token. */
export class Thread {
  messages = $state<Message[]>([]);
  /** `lost`: it was open to this person, and is not any more. */
  state = $state<"loading" | "ready" | "missing" | "lost" | "failed">("loading");
  /** A reply is being prepared or written, for anybody. */
  busy = $state(false);
  /** Null while nothing but the list speaks of this conversation. */
  head = $state.raw<ThreadHead | null>(null);
  /** True where several people write: messages and replies come through `follow`. */
  live = $state(false);
  /** The line is cut and will come back. */
  offline = $state(false);
  /** The last message, when it was read without any reply. */
  unanswered = $state.raw<Message | null>(null);
  /** Whose question is being answered. */
  asker = $state("");
  typing = $state.raw<readonly string[]>([]);
  /** Token to value, as far as this browser could work it out. */
  values: ReadonlyMap<string, string> = new Map();
  /** The programs that the AI asked this page to run, and what waits for a yes to leave, by step. */
  programs = new SvelteMap<number, Program | Consent>();
  /** Files sent from this page. After a reload, only their text is left. */
  #sent: SentFile[] = [];
  /** Its project, when a message leaves. */
  project: number | null = null;
  /** Where several people write: the questions that left from this page. Its programs are theirs. */
  #asked = new Set<number>();

  constructor(readonly id: number) {}

  /** What waits for this person to say yes or no. */
  get asks(): "program" | "sending" | null {
    const asking = [...this.programs.values()].find((program) => program.phase === "asking");
    return asking ? (asking instanceof Program ? "program" : "sending") : null;
  }

  /** The person goes elsewhere: nothing runs, nor waits for an answer, behind their back. */
  leave(): void {
    for (const program of this.programs.values()) program.leave();
  }

  async load(): Promise<void> {
    this.state = "loading";
    try {
      await this.#read();
      this.state = "ready";
    } catch (error) {
      const status = error && typeof error === "object" && "status" in error ? error.status : 0;
      this.state = status === 404 || status === 403 ? "missing" : "failed";
    }
  }

  /** True when several people wrote here, or may. */
  get joint(): boolean {
    if (this.live || this.head?.joint) return true;
    return new Set(this.messages.filter((message) => message.author).map((message) => message.author)).size > 1;
  }

  async #read(): Promise<void> {
    const stored = await conversations.messages(this.id);
    this.messages = stored.map((message) => this.#fromApi(message));
    this.#last = Math.max(0, ...this.messages.map((message) => message.order));
    const last = this.messages.at(-1);
    this.unanswered = last?.role === "user" ? last : null;
  }

  /** `id` keeps the place of a message on the page when a newer form replaces it. */
  #fromApi(stored: ApiMessage, id = nextId++): Message {
    const message = new Message(id, stored.role, stored.provider, stored.model, stored.created_at, stored.clear);
    message.order = stored.id ?? 0;
    message.author = stored.author ?? "";
    message.authorMasked = (stored.role === "user" && stored.author_anonymized) || null;
    this.#mark(message, stored);
    if (message.authorMasked) this.values = new Map([...this.values, [message.authorMasked, message.author]]);
    this.#settle(message, stored.anonymized_content, stored.content);
    message.knowledge = stored.knowledge ?? null;
    this.#showSteps(message, stored.steps);
    return message;
  }

  /** What else the person must know of a message. */
  #mark(message: Message, marks: Pick<ApiMessage, "truncated" | "without_tools" | "without_connectors" | "memory">): void {
    message.truncated = marks.truncated ?? false;
    message.withoutTools = marks.without_tools ?? false;
    message.withoutConnectors = marks.without_connectors ?? false;
    message.memory = marks.memory ?? 0;
  }

  /** `mine`: this page asked the question, so it runs the programs of the reply. */
  #showSteps(message: Message, steps: ToolStep[] | undefined, mine = false): void {
    if (!steps) return;
    message.steps = steps;
    for (const step of steps) {
      const ended = step.status === "done" || step.status === "failed";
      for (const [masked, real] of [
        [step.input_anonymized, step.input],
        [step.output_anonymized, step.output],
      ] as const) {
        this.values = new Map([...pairsOf(paired(masked, real, this.values)), ...this.values]);
      }
      const program = this.programs.get(step.id);
      if (program && ended) program.end();
      else if (!program && mine && step.status === "waiting") {
        const asked =
          step.tool === "run_code" && !step.via
            ? new Program(this.id, step, () => this.#material())
            : new Consent(this.id, step);
        this.programs.set(step.id, asked);
      }
    }
  }

  /**
   * What a program finds in /data: the documents of the project as text, the files of this page
   * with their text, and the text of those sent before.
   */
  async #material(): Promise<GivenFile[]> {
    const encoder = new TextEncoder();
    const text = (content: string) => encoder.encode(content).buffer;
    const files: GivenFile[] = [];
    if (this.project) {
      const project = this.project;
      const items = (await projects.items(project)).slice(0, PROJECT_FILES);
      for (const { name, content = "" } of await Promise.all(items.map((item) => projects.item(project, item.id)))) {
        const plain = /\.(?:txt|md|csv|json)$/i.test(name) ? name : `${name}.txt`;
        files.push({ name: plain.replaceAll("/", "_"), bytes: text(content) });
      }
    }
    for (const { file, ext, text: read } of this.#sent) {
      const name = file.name.replaceAll("/", "_");
      files.push({ name, bytes: await file.arrayBuffer() });
      if (!["txt", "md"].includes(ext)) files.push({ name: `${name}.txt`, bytes: text(read) });
    }
    const known = new Set(this.#sent.map((sent) => sent.text.trim()));
    const parts = this.messages.filter((message) => message.role === "user").flatMap((m) => splitAttachments(m.segments));
    for (const { file, segments } of parts) {
      const content = segments.map((s) => (s.kind === "text" ? s.text : (s.value ?? s.token))).join("");
      if (!file || known.has(content.trim())) continue;
      files.push({ name: `file-${files.length + 1}.${file.toLowerCase()}.txt`, bytes: text(content) });
    }
    return files;
  }

  /** Sets both texts of a message, and remembers the values it reveals. */
  #settle(message: Message, masked: string, real: string): void {
    message.masked = masked;
    message.segments = paired(masked, real, this.values);
    this.values = new Map([...pairsOf(message.segments), ...this.values]);
  }

  /**
   * Sends a text that was already checked. Throws when nothing was stored,
   * so that the composer keeps the text.
   */
  async send(
    text: string,
    masked: string,
    options: Omit<OutgoingMessage, "content">,
    files: readonly SentFile[] = [],
  ): Promise<void> {
    const now = Date.now() / 1000;
    const question = new Message(nextId++, "user", null, null, now, !options.anonymize);
    question.status = "pending";
    this.#settle(question, options.anonymize ? masked : text, text);
    const reply = new Message(nextId++, "assistant", options.provider, options.model, now);
    reply.status = "pending";

    this.busy = true;
    const count = this.messages.length;
    this.messages.push(question, reply);
    this.#sent.push(...files);
    let started = false;
    let real = "";
    let timer: ReturnType<typeof setTimeout> | undefined;
    const flush = () => {
      timer = undefined;
      reply.segments = markKnown(holdBackPartialToken(real), this.values);
    };

    try {
      for await (const event of conversations.stream(this.id, { content: text, ...options })) {
        started = true;
        question.status = "done";
        if (event.error !== undefined) {
          if (event.text) real = event.text;
          throw new ApiError(event.error, 502, null, event.code ?? null);
        }
        if (event.done) {
          clearTimeout(timer);
          if (event.user_message_anonymized !== null) this.#settle(question, event.user_message_anonymized, text);
          this.#settle(reply, event.text_anonymized, event.text);
          reply.knowledge = event.knowledge ?? null;
          this.#mark(reply, event);
          if (event.remember) remembered.heard(this.id, event.remember);
          this.#showSteps(reply, event.steps);
          reply.status = "done";
          return;
        }
        this.#showSteps(reply, event.steps, true);
        real = event.text;
        timer ??= setTimeout(flush, FLUSH_MS);
      }
      throw new Error("");
    } catch (error) {
      clearTimeout(timer);
      if (!started) {
        this.messages.splice(count);
        this.#sent.splice(this.#sent.length - files.length);
        throw error;
      }
      if (real) flush();
      reply.status = "no-reply";
      reply.error = error;
    } finally {
      this.busy = false;
      for (const program of this.programs.values()) program.end();
      void tools.recheck(this.id);
    }
  }

  /**
   * Sends where several people write. Throws when nothing was stored. The
   * message and its reply then come as they come to everybody.
   */
  async post(text: string, options: Omit<OutgoingMessage, "content">, files: readonly SentFile[] = []): Promise<void> {
    this.#typed = 0;
    const { id } = await conversations.post(this.id, { content: text, ...options });
    this.#sent.push(...files);
    this.#asked.add(id);
    // The reply may have started before this answer came.
    if (this.#reply?.order === id + 0.5) this.#showSteps(this.#reply, this.#reply.steps, true);
  }

  async stop(): Promise<void> {
    await conversations.stop(this.id);
  }

  /** Last stored message received, from which to come back. */
  #last = 0;
  /** The reply being written. */
  #reply: Message | null = null;
  #replyText = "";
  #typed = 0;
  /** Everything stored was received: what comes next is new. */
  #caughtUp = false;

  /** Says, not too often, that this person is writing. */
  typed(): void {
    if (!this.live || this.offline || Date.now() - this.#typed < TYPING_EVERY) return;
    this.#typed = Date.now();
    conversations.typing(this.id).catch(() => undefined);
  }

  /** Receives what others write, and the replies, until the returned function is called. */
  follow(): () => void {
    const abort = new AbortController();
    this.live = true;
    void this.#follow(abort.signal);
    return () => {
      abort.abort();
      this.typing = [];
      this.offline = false;
    };
  }

  async #follow(signal: AbortSignal): Promise<void> {
    let delay = RETRY.first;
    while (!signal.aborted) {
      const line = new AbortController();
      const cut = () => line.abort();
      signal.addEventListener("abort", cut);
      this.#caughtUp = false;
      let silence = setTimeout(cut, SILENCE);
      try {
        // Messages sent while the conversation was private came without their number.
        if (this.messages.some((message) => !message.order)) await this.#read();
        for await (const event of conversations.follow(this.id, this.#last, line.signal)) {
          if (signal.aborted) return;
          clearTimeout(silence);
          silence = setTimeout(cut, SILENCE);
          delay = RETRY.first;
          this.offline = false;
          this.#receive(event);
        }
      } catch (error) {
        if (signal.aborted) return;
        if (error instanceof ApiError) {
          if (error.status === 404) return this.#lose();
          // The sign-in page takes over.
          if (error.status === 401) return;
          if (error.retryAfter) delay = Math.max(delay, error.retryAfter * 1000);
        }
        this.offline = true;
      } finally {
        clearTimeout(silence);
        signal.removeEventListener("abort", cut);
      }
      this.typing = [];
      await pause(delay, signal);
      delay = Math.min(delay * 2, RETRY.last);
    }
  }

  /** Nothing of it stays on the page. */
  #lose(): void {
    this.leave();
    this.programs.clear();
    this.#sent = [];
    this.messages = [];
    this.values = new Map();
    this.#reply = null;
    this.busy = false;
    this.typing = [];
    this.state = "lost";
  }

  #receive(event: LiveEvent): void {
    switch (event.name) {
      case "conversation":
        this.head = event.data;
        this.live = event.data.shared;
        break;
      case "message":
        this.#store(event.data);
        break;
      case "ready":
        // A reply still in progress is told again, in full, right after.
        this.#end();
        this.#markRead();
        break;
      case "writing":
        if (!event.data) this.#end();
        else if ("more" in event.data) this.#write(event.data.more, event.data.steps);
        else this.#begin(event.data.asker, event.data.question, event.data.text, event.data.steps);
        break;
      case "failed": {
        const failed = new Message(nextId++, "assistant", null, null, Date.now() / 1000);
        failed.status = "no-reply";
        failed.error = new ApiError(event.data.error, 502, null, event.data.code ?? null);
        failed.order = this.#last + 0.5;
        this.#place(failed);
        break;
      }
      case "typing":
        this.typing = event.data;
    }
  }

  #store(stored: ApiMessage): void {
    const order = stored.id ?? 0;
    const isReply = stored.role === "assistant" && this.#reply !== null;
    this.#place(this.#fromApi(stored, isReply ? this.#reply!.id : undefined));
    if (isReply) {
      this.#reply = null;
      this.busy = false;
      void tools.recheck(this.id);
    }
    this.#last = Math.max(this.#last, order);
    if (this.#caughtUp) this.#markRead();
  }

  /** At its place, instead of an earlier form of the same message. */
  #place(message: Message): void {
    const others = this.messages.filter((other) => other.id !== message.id && other.order !== message.order);
    const next = others.findIndex((other) => other.order > message.order);
    others.splice(next < 0 ? others.length : next, 0, message);
    this.messages = others;
  }

  #begin(asker: string, question: number, text: string, steps?: ToolStep[]): void {
    this.#end();
    const reply = new Message(nextId++, "assistant", null, null, Date.now() / 1000);
    reply.status = "pending";
    reply.order = question + 0.5;
    this.#reply = reply;
    this.#replyText = "";
    this.asker = asker;
    this.busy = true;
    this.#place(reply);
    this.#write(text, steps);
  }

  #write(more: string, steps?: ToolStep[]): void {
    if (!this.#reply) return;
    this.#showSteps(this.#reply, steps, this.#asked.has(this.#reply.order - 0.5));
    this.#replyText += more;
    this.#reply.segments = markKnown(holdBackPartialToken(this.#replyText), this.values);
  }

  #end(): void {
    const reply = this.#reply;
    if (!reply) return;
    this.messages = this.messages.filter((message) => message.id !== reply.id);
    this.#reply = null;
    this.busy = false;
  }

  #markRead(): void {
    this.#caughtUp = true;
    if (this.live && this.#last) conversations.read(this.id, this.#last).catch(() => undefined);
  }
}

function pause(time: number, signal: AbortSignal): Promise<void> {
  return new Promise((resolve) => {
    const timer = setTimeout(resolve, time);
    const end = () => {
      clearTimeout(timer);
      resolve();
    };
    signal.addEventListener("abort", end, { once: true });
  });
}

/** A text with its values, from its two forms. */
export function paired(masked: string, real: string, values: ReadonlyMap<string, string>): Segment[] {
  return align(masked, real, values) ?? fallback(masked, real);
}

/** The two texts do not line up: show the real one, tokens stay countable in the masked one. */
function fallback(masked: string, real: string): Segment[] {
  if (masked === real) {
    return parseMasked(masked).map((part) =>
      part.kind === "text" ? part : { kind: "masked", token: part.token, value: null },
    );
  }
  return [{ kind: "text", text: real }];
}
