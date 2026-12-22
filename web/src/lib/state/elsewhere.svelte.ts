import { ApiError } from "../api/client";
import { shares } from "../api/endpoints";
import type { MaskedFile, RestoredFile } from "../api/types";
import { align, type Segment } from "../tokens/align";
import { countTokens } from "../tokens/parse";
import { copyText } from "../util/browser";
import { hold } from "./unsaved";

const MAX_BYTES = 20 * 1024 * 1024;

export interface ShareOptions {
  title: string;
  expires: string;
  exportable: boolean;
}

/**
 * The round trip with an AI opened in another tab. It lives outside the page:
 * looking at a conversation in between must not lose the way back.
 */
class Elsewhere {
  text = $state("");
  reply = $state("");
  masked = $state("");
  /** The last file masked, and what it was called. */
  file = $state.raw<(MaskedFile & { name: string }) | null>(null);
  /** The same one, brought back by the AI. */
  returned = $state.raw<RestoredFile | null>(null);
  code = $state("");
  /** One more text or file, with the same tokens. */
  adding = $state(false);
  /** Name shown when coming back to an earlier exchange. */
  name = $state("");
  copied = $state(false);
  busy = $state(false);
  /** Name of the file being masked or restored. */
  reading = $state("");
  restored = $state("");
  segments = $state.raw<readonly Segment[]>([]);

  /** Tokens of the reply that this code does not know. */
  readonly unknown = $derived(countTokens(this.restored));
  readonly withoutToken = $derived(Boolean(this.restored) && countTokens(this.reply) === 0);

  async mask({ title, expires, exportable }: ShareOptions): Promise<void> {
    await this.#run(async () => {
      const made = this.code
        ? await shares.extend(this.code, this.text)
        : await shares.create({
            content: this.text,
            title: title.trim() || null,
            expires_in_hours: expires === "none" ? null : Number(expires),
            export_allowed: exportable,
          });
      await this.#give(made.share_code, made.anonymized);
    });
  }

  async maskFile(file: File, { title, expires, exportable }: ShareOptions): Promise<void> {
    await this.#read(file, async () => {
      const wanted: Record<string, string> = this.code
        ? { share_code: this.code }
        : { title: title.trim(), expires_in_hours: expires, export_allowed: String(exportable) };
      const made = await shares.maskFile(file, wanted);
      this.file = { ...made, name: file.name };
      // Without a copy, the text is what goes to the AI.
      if (made.file === null) await this.#give(made.share_code, made.anonymized);
      else this.#made(made.share_code);
    });
  }

  async restoreFile(file: File): Promise<void> {
    await this.#read(file, async () => {
      this.returned = await shares.restoreFile(this.code.trim(), file);
      this.restored = "";
    });
  }

  async restore(): Promise<void> {
    const reply = this.reply;
    if (!reply.trim()) return;
    await this.#run(async () => {
      const { text } = await shares.restore(this.code.trim(), reply);
      this.segments = align(reply, text) ?? [{ kind: "text", text }];
      this.restored = text;
      this.returned = null;
    });
  }

  /** Takes up an earlier exchange, or a code received from a colleague. */
  resume(code: string, name: string): void {
    this.reset();
    this.code = code;
    this.name = name;
  }

  reset(): void {
    this.text = this.reply = this.masked = this.code = this.name = this.restored = "";
    this.segments = [];
    this.file = this.returned = null;
    this.copied = this.adding = false;
  }

  #made(code: string): void {
    this.code = code;
    this.name = "";
    this.adding = false;
  }

  async #give(code: string, masked: string): Promise<void> {
    this.masked = masked;
    this.text = "";
    this.#made(code);
    this.copied = await copyText(masked);
  }

  /** The server says the same, after the whole file travelled. */
  async #read(file: File, action: () => Promise<void>): Promise<void> {
    if (this.busy) return;
    if (file.size > MAX_BYTES) throw new ApiError("", 413);
    this.reading = file.name;
    await this.#run(action).finally(() => (this.reading = ""));
  }

  async #run(action: () => Promise<void>): Promise<void> {
    this.busy = true;
    try {
      await action();
    } finally {
      this.busy = false;
    }
  }
}

export const elsewhere = new Elsewhere();
// Once masked, the text is found again in the earlier ones. A copy is kept by nobody else.
hold(() => Boolean(elsewhere.text.trim()));
