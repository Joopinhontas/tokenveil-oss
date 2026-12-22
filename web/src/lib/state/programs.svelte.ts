import { ApiError } from "../api/client";
import { conversations } from "../api/endpoints";
import type { MadeFile, PageReport, ToolStep } from "../api/types";
import type { GivenFile } from "../tools/python";
import { tools } from "./tools.svelte";

/** The server forgets a page that says nothing for 75 seconds, and a hidden page speaks once a minute. */
const BEAT = 5_000;

/** Tells the windows of one person apart. */
const PAGE = [...crypto.getRandomValues(new Uint8Array(12))].map((byte) => byte.toString(16).padStart(2, "0")).join("");

/** Something that the AI wants and that waits for the person who asked the question, in their page. */
abstract class Call {
  /** `elsewhere`: another window of this person has it. */
  phase = $state<"asking" | "starting" | "running" | "over" | "elsewhere">("asking");
  #beat: ReturnType<typeof setInterval>;
  /** The first words to the server, which take the call for this window. */
  protected readonly taken: Promise<boolean>;

  constructor(
    readonly conversation: number,
    readonly step: ToolStep,
  ) {
    this.#beat = setInterval(() => void this.tell(this.#alive), BEAT);
    this.taken = this.tell(this.#alive);
  }

  get active(): boolean {
    return this.phase === "asking" || this.phase === "starting" || this.phase === "running";
  }

  get #alive(): PageReport {
    return { state: this.phase === "asking" ? "waiting" : "running" };
  }

  refuse(): Promise<void> {
    return this.finish({ state: "refused" });
  }

  /** The person leaves: the reply must not wait for them. */
  leave(): void {
    if (this.active) void this.finish({ state: "closed" });
  }

  /** The server does not wait for it any more. */
  end(): void {
    if (this.active) this.phase = "over";
    clearInterval(this.#beat);
  }

  protected async finish(report: PageReport): Promise<void> {
    if (!this.active) return;
    this.end();
    await this.tell(report);
  }

  /** False when the server did not get it. */
  protected async tell(report: PageReport): Promise<boolean> {
    try {
      await conversations.report(this.conversation, this.step.id, PAGE, report);
      return true;
    } catch (error) {
      // Anything else is a passing trouble: the next beat tries again.
      if (error instanceof ApiError && this.active) {
        if (error.status === 409) {
          this.end();
          this.phase = "elsewhere";
        } else if (error.status === 410 || error.status === 404) this.end();
      }
      return false;
    }
  }
}

/** A program that the AI asks to run, in the page of the person who asked the question. */
export class Program extends Call {
  /** The files it made. They only exist in this page. */
  made = $state.raw<MadeFile[]>([]);
  #abort = new AbortController();

  constructor(
    conversation: number,
    step: ToolStep,
    /** The files of the conversation, read when the program starts. */
    readonly files: () => Promise<GivenFile[]>,
  ) {
    super(conversation, step);
    // The server says it, because it also knows when that trust ended.
    void this.taken.then(() => {
      if (this.phase === "asking" && step.trusted) void this.run();
    });
  }

  /** `always`: the next programs of this conversation start without asking. */
  async run(always = false): Promise<void> {
    if (this.phase !== "asking") return;
    this.phase = "starting";
    void this.tell({ state: "running" });
    if (always) tools.change(this.conversation, { trusted: true }).catch(() => undefined);
    try {
      const python = tools.offered?.python;
      if (!python) throw new Error("no Python");
      const [module, files] = await Promise.all([import("../tools/python"), this.files()]);
      const started = () => {
        if (this.phase === "starting") this.phase = "running";
      };
      const ended = await module.run(python, this.step.input, files, started, this.#abort.signal);
      if (!this.active) return;
      if (ended.state === "done") {
        this.made = ended.files;
        const { output, error } = ended;
        const made = ended.files.map(({ name, bytes }) => ({ name, size: bytes.byteLength }));
        await this.finish({ state: "done", output, error, files: made });
      } else await this.finish(ended);
    } catch {
      if (this.active) await this.finish({ state: "failed", reason: "load" });
    }
  }

  stop(): Promise<void> {
    return this.finish({ state: "stopped" });
  }

  override end(): void {
    super.end();
    this.#abort.abort(new Error("over"));
  }
}

/** Words that would leave for a search or a connector, and that wait for a yes. */
export class Consent extends Call {
  sending = $state(false);

  async allow(): Promise<void> {
    if (this.phase !== "asking" || this.sending) return;
    this.sending = true;
    // Without an answer of the server nothing left: the question stays.
    if (await this.tell({ state: "allowed" })) this.end();
    this.sending = false;
  }
}
