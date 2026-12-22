import { ApiError } from "../api/client";
import { files, projects as api, terms } from "../api/endpoints";
import type { ReadingNote } from "../api/types";
import { i18n } from "../i18n/index.svelte";
import { withAttachments } from "../tokens/attachments";
import { safeTitle } from "../tokens/describe";
import { extensionOf } from "../util/browser";
import { formatDateTime } from "../util/time";
import { chats } from "./chats.svelte";
import { memory } from "./memory.svelte";
import { Preview } from "./preview.svelte";
import { projects } from "./projects.svelte";
import { router } from "./router.svelte";
import { session } from "./session.svelte";
import { tools } from "./tools.svelte";
import { hold } from "./unsaved";

/** What the server reads, as for the documents of a project. Pictures need text recognition there. */
export const CHAT_FORMATS = [".docx", ".xlsx", ".pptx", ".pdf", ".txt", ".md", ".log", ".csv", ".tsv", ".json", ".png", ".jpg", ".jpeg"];
const MAX_BYTES = 20 * 1024 * 1024;
const IN_PROGRESS = "reply_in_progress";
const NONE: ReadonlyMap<string, string> = new Map();

export class Attachment {
  state = $state<"reading" | "ready" | "failed">("reading");
  text = $state("");
  /** What the server could not read in it: it is not sent either. */
  notes = $state.raw<ReadingNote[]>([]);
  error = $state.raw<unknown>(null);
  readonly ext: string;

  constructor(readonly file: File) {
    this.ext = extensionOf(file.name);
  }

  async read(): Promise<void> {
    this.state = "reading";
    try {
      if (!CHAT_FORMATS.includes(`.${this.ext}`)) throw new ApiError("", 400, null, "file_unsupported");
      if (this.file.size > MAX_BYTES) throw new ApiError("", 413);
      const { text, notes } = await files.extract(this.file);
      if (!text.trim()) throw new ApiError("", 400, null, "file_empty");
      this.text = text;
      this.notes = notes;
      this.state = "ready";
    } catch (error) {
      this.error = error;
      this.state = "failed";
    }
  }
}

type Draft = Pick<ComposerState, "text" | "attachments" | "pasted" | "bare">;

/** What is being written in one conversation. Lives in memory only: it holds real values. */
export class ComposerState {
  text = $state("");
  attachments = $state<Attachment[]>([]);
  /** True when the person chose to send without masking. */
  bare = $state(false);
  sending = $state(false);
  failure = $state.raw<unknown>(null);
  readonly preview: Preview;

  /** Part of the text was pasted: none of it is taken for something to remember. */
  pasted = false;
  /** Characters that came in whole since the field was empty. */
  #brought = 0;
  /** What was being written when an earlier message was sent again. */
  #aside: Draft | null = null;

  /** What blocks the message, in one sentence: a document of the project, or a line of the memory. */
  culprit = $state<string | null>(null);

  constructor(
    readonly conversation: number,
    /** Where a new conversation will be placed. */
    readonly project: number | null,
  ) {
    this.preview = new Preview(project, () => !memory.without(0));
    this.bare = session.prefs.anonymize_default === "false";
  }

  get full(): string {
    return withAttachments(
      this.text,
      this.attachments.filter((file) => file.state === "ready"),
    );
  }

  get empty(): boolean {
    return !this.full.trim();
  }

  get #thread() {
    return chats.current?.id === this.conversation ? chats.current : null;
  }

  /** Several people write here. */
  get joint(): boolean {
    return this.#thread?.joint ?? false;
  }

  get choice() {
    return this.joint ? session.companyChoice : session.choice;
  }

  get canSend(): boolean {
    return (
      !this.empty &&
      !this.sending &&
      // Among several people, sending too early is answered with a sentence.
      (!chats.current?.busy || Boolean(this.#thread?.live)) &&
      this.choice !== null &&
      this.attachments.every((file) => file.state !== "reading")
    );
  }

  get #known(): ReadonlyMap<string, string> {
    return this.#thread?.values ?? NONE;
  }

  /**
   * A text came in whole, pasted or dropped. A name or a number is often pasted in one's own sentence. More than that, at once
   * or piece by piece, is a quotation.
   */
  came(text: string): void {
    this.#brought += text.length;
    if (this.#brought > 80 || text.trim().includes("\n")) this.pasted = true;
  }

  /** To call whenever the text changes. */
  changed(): void {
    this.failure = null;
    this.culprit = null;
    if (this.text.trim()) this.#thread?.typed();
    else this.#typedOnly();
    if (session.prefs.auto_preview !== "false") this.preview.schedule(this.conversation, this.full, this.#known);
    else if (this.preview.source !== this.full) this.preview.reset();
  }

  /** The message left: the field is empty, or takes back what was put aside. */
  #sent(): void {
    this.text = "";
    this.attachments = [];
    this.#typedOnly();
    this.preview.reset();
    if (this.#aside) Object.assign(this, this.#aside);
    this.#aside = null;
    if (this.text) this.changed();
  }

  #draft(): Draft {
    return { text: this.text, attachments: this.attachments, pasted: this.pasted, bare: this.bare };
  }

  /** Sends again a message that got no reply. What was being written comes back once it has left. */
  async resend(text: string, bare: boolean): Promise<void> {
    if (this.sending) return;
    this.#aside ??= this.#draft();
    // What it was made of was judged the first time.
    Object.assign(this, { text, attachments: [], pasted: true, bare });
    await this.send();
  }

  /** The field is empty: what comes next is judged anew. */
  #typedOnly(): void {
    this.pasted = false;
    this.#brought = 0;
  }

  /** The project whose texts and memory go with the message. */
  get place(): number | null {
    if (!this.conversation) return this.project;
    return chats.find(this.conversation)?.project_id ?? this.#thread?.head?.project_id ?? null;
  }

  /** Something else than the text changed in what leaves. */
  recheck(): void {
    this.preview.reset();
    this.changed();
  }

  check(): Promise<boolean> {
    return this.preview.run(this.conversation, this.full, this.#known);
  }

  async attach(list: Iterable<File>): Promise<void> {
    const added = [...list].map((file) => new Attachment(file));
    this.attachments.push(...added);
    await Promise.all(added.map((file) => file.read()));
    this.changed();
  }

  detach(file: Attachment): void {
    this.attachments = this.attachments.filter((other) => other !== file);
    this.changed();
  }

  /** Adds a company term, then checks the text again with it. */
  async protect(term: string): Promise<void> {
    await terms.add({ term, is_regex: false, label: "CUSTOM_TERM" });
    this.preview.reset();
    await this.check();
  }

  async send(): Promise<void> {
    const choice = this.choice;
    if (!this.canSend || !choice) return;
    if (this.#thread?.live && this.#thread.busy) {
      this.failure = new ApiError("", 409, null, IN_PROGRESS);
      return;
    }
    const text = this.full;
    this.sending = true;
    this.failure = null;
    try {
      // Nothing leaves without a masked version of this exact text. In clear, the check only serves the title.
      const checked = await this.check();
      if (!checked && !this.bare) return;
      if (this.full !== text) return;
      const masked = checked ? this.preview.masked : text;

      const isNew = this.conversation === 0;
      const fallback = `${i18n.t.thread.label} ${formatDateTime(Date.now() / 1000)}`;
      const thread = isNew
        ? await chats.create(checked ? safeTitle(masked, fallback) : fallback, this.project, !memory.without(0))
        : chats.current;
      if (!thread) return;
      // Without them the message would leave for another answer than the one expected.
      if (isNew) {
        await tools.adopt(thread.id).catch(async (error: unknown) => {
          await chats.remove(thread.id).catch(() => undefined);
          throw error;
        });
      }

      const inProject = chats.find(thread.id)?.project_id ?? thread.head?.project_id ?? null;
      thread.project = inProject;
      const { provider, model, source, connection } = choice;
      const options = {
        anonymize: !this.bare,
        provider,
        model,
        ...(session.catalogHasSources && { source }),
        ...(connection && { connection_id: connection }),
        ...(this.pasted && { pasted: true }),
      };
      if (thread.live) {
        // The text stays where it is until the server has stored the message.
        try {
          await thread.post(text, options, this.attachments);
        } catch (error) {
          await this.explain(error, inProject);
          throw error;
        }
        if (this.full === text) this.#sent();
        if (!chats.find(thread.id)) void chats.refresh();
        return;
      }
      const draft = this.#draft();
      const again = this.#aside !== null;
      this.#sent();
      const sent = thread.send(text, masked, options, draft.attachments);
      if (isNew) router.go(`#/c/${thread.id}`, { replace: true });
      this.sending = false;
      try {
        await sent;
        if (isNew) memory.adopted();
      } catch (error) {
        // The server refused before calling the AI: give the text back.
        if (isNew) {
          await chats.remove(thread.id).catch(() => undefined);
          router.go(this.project ? `#/projects/${this.project}/new` : "#/", { replace: true });
        }
        if (again) this.#aside = this.#draft();
        if (again) Object.assign(this, draft);
        else if (!this.text) Object.assign(this, { text: draft.text, attachments: draft.attachments, pasted: draft.pasted });
        await this.explain(error, inProject);
        this.failure = error;
      }
    } catch (error) {
      this.failure = error;
    } finally {
      this.sending = false;
    }
  }

  /** A refusal that comes from the project, or from the memory: asks again what is open, and names the text. */
  async explain(error: unknown, project = this.place): Promise<void> {
    this.culprit = null;
    if (error instanceof ApiError && error.line !== null) {
      await memory.load();
      const line = memory.book?.places.flatMap((place) => place.lines).find((one) => one.id === error.line);
      if (line) this.culprit = i18n.t.memory.culprit(line.text);
      return;
    }
    if (!project || !(error instanceof ApiError)) return;
    if (error.code === "project_unavailable") await projects.load();
    if (error.item === "instructions") this.culprit = i18n.t.projects.culprit(i18n.t.projects.instructions);
    else if (error.item !== null) {
      const items = await api.items(project).catch(() => []);
      const name = items.find((item) => item.id === error.item)?.name;
      if (name) this.culprit = i18n.t.projects.culprit(name);
    }
  }

  /** True when the failure happened while masking, not while contacting the server. */
  get blocked(): boolean {
    // Refused because of a reply that has ended since.
    if (this.failure instanceof ApiError && this.failure.code === IN_PROGRESS && !this.#thread?.busy) return false;
    return this.failure !== null || (!this.bare && this.preview.state === "failed");
  }

  get cause(): unknown {
    const cause = this.failure ?? this.preview.error;
    // A server error without a name on these routes means that the masking engine failed.
    return cause instanceof ApiError && cause.status >= 500 && !cause.code ? null : cause;
  }
}

const states = new Map<string, ComposerState>();
hold(() => [...states.values()].some((state) => state.text.trim() || state.attachments.length));

/** Conversation 0 is a new one, in a project or not. */
export function composerFor(conversation: number, project: number | null = null): ComposerState {
  const key = `${conversation}/${project ?? ""}`;
  let state = states.get(key);
  if (!state) states.set(key, (state = new ComposerState(conversation, project)));
  return state;
}
