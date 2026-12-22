import { ApiError } from "../api/client";
import { conversations } from "../api/endpoints";
import { align, type Segment } from "../tokens/align";
import { countTokens } from "../tokens/parse";

export type PreviewState = "idle" | "checking" | "ready" | "failed" | "limited";

const DEBOUNCE_MS = 450;
/**
 * Previews and messages share the same limit of 40 requests a minute on the
 * server. Automatic previews stop before it, so that sending always works.
 */
const AUTOMATIC_PER_MINUTE = 24;

/**
 * Asks the server what the text being written will look like once masked.
 * Nothing can be sent without a successful answer for that exact text.
 */
export class Preview {
  state = $state<PreviewState>("idle");
  masked = $state("");
  segments = $state.raw<Segment[]>([]);
  /** The text that `masked` is the answer for. */
  source = $state("");
  error = $state.raw<unknown>(null);

  constructor(
    /** Where a conversation that does not exist yet will be placed. */
    readonly project: number | null = null,
    /** It will be opened with the memory of its author. */
    readonly memory: () => boolean = () => true,
  ) {}

  #timer: ReturnType<typeof setTimeout> | undefined;
  #abort: AbortController | null = null;
  #recent: number[] = [];

  get count(): number {
    return countTokens(this.masked);
  }

  /** Called on every keystroke. */
  schedule(conversation: number, text: string, known: ReadonlyMap<string, string>): void {
    clearTimeout(this.#timer);
    if (!text.trim()) return this.reset();
    if (text === this.source && this.state === "ready") return;
    this.state = "checking";
    this.#timer = setTimeout(() => {
      const cutoff = Date.now() - 60_000;
      this.#recent = this.#recent.filter((at) => at > cutoff);
      if (this.#recent.length >= AUTOMATIC_PER_MINUTE) {
        this.#timer = setTimeout(() => void this.run(conversation, text, known), this.#recent[0]! - cutoff);
        return;
      }
      this.#recent.push(Date.now());
      void this.run(conversation, text, known);
    }, DEBOUNCE_MS);
  }

  /** Checks now. Resolves to true when the text can be sent. */
  async run(conversation: number, text: string, known: ReadonlyMap<string, string>): Promise<boolean> {
    clearTimeout(this.#timer);
    if (text === this.source && this.state === "ready") return true;
    this.#abort?.abort();
    const abort = (this.#abort = new AbortController());
    this.state = "checking";
    try {
      const masked = await conversations.preview(conversation, { project: this.project, memory: this.memory() }, text, abort.signal);
      if (abort.signal.aborted) return false;
      this.masked = masked;
      this.segments = align(masked, text, known) ?? [];
      this.source = text;
      this.state = "ready";
      return true;
    } catch (error) {
      if (abort.signal.aborted) return false;
      this.error = error;
      this.state = error instanceof ApiError && error.status === 429 ? "limited" : "failed";
      return false;
    }
  }

  reset(): void {
    clearTimeout(this.#timer);
    this.#abort?.abort();
    this.state = "idle";
    this.masked = "";
    this.source = "";
    this.segments = [];
    this.error = null;
  }
}
