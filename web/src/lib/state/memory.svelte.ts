import { SvelteMap } from "svelte/reactivity";
import { conversations, memory as api } from "../api/endpoints";
import { explainCode } from "../i18n/errors";
import type { ChatMemory, Heard, Memory, MemoryLine } from "../api/types";
import { toasts } from "./toasts.svelte";

/** What this person has remembered from one conversation to the next. */
class Remembered {
  /** The administrator opened it. */
  allowed = $state(false);
  /** Every line. Undefined until it was read. */
  book = $state.raw<Memory | undefined>(undefined);
  error = $state.raw<unknown>(null);
  #chats = new SvelteMap<number, ChatMemory>();
  /** The next conversation starts without it. */
  #without = $state(false);
  /** Lines answered here: a slower reading, asked before the answer, must not bring them back. */
  #answered = new Set<number>();

  get value(): Memory | undefined {
    return this.book;
  }

  /** Something to show: it is open, or something of it is left. */
  get offered(): boolean {
    const { book } = this;
    return this.allowed || Boolean(book && (book.places.length || book.closed));
  }

  get on(): boolean {
    return this.allowed && this.book?.on === true;
  }

  async load(): Promise<void> {
    this.error = null;
    try {
      this.book = await api.get();
    } catch (error) {
      this.error = error;
    }
  }

  /** The lines of a place: a project, or null outside any of them. */
  lines(project: number | null): MemoryLine[] {
    return this.book?.places.find((place) => place.project_id === project)?.lines ?? [];
  }

  /** How many kept lines come from these conversations. */
  from(chats: ReadonlySet<number>): number {
    const lines = this.book?.places.flatMap((place) => place.lines) ?? [];
    return lines.filter((line) => line.conversation_id !== null && chats.has(line.conversation_id)).length;
  }

  of(conversation: number): ChatMemory | undefined {
    return this.#chats.get(conversation);
  }

  /** Conversation 0 is a new one. */
  without(conversation: number): boolean {
    return conversation ? (this.of(conversation)?.without ?? false) : this.#without;
  }

  /** Reads what it does in a conversation. Without an answer, nothing changes on the page. */
  async look(conversation: number): Promise<void> {
    if (!this.on || !conversation) return;
    const found = await api.of(conversation).catch(() => null);
    if (found) this.#chats.set(conversation, { ...found, proposed: this.#open(found.proposed) });
  }

  #open(lines: readonly MemoryLine[]): MemoryLine[] {
    return lines.filter((line) => !this.#answered.has(line.id));
  }

  async turn(on: boolean): Promise<void> {
    await api.turn(on);
    this.#chats.clear();
    await this.load();
  }

  async use(conversation: number, use: boolean): Promise<void> {
    if (!conversation) {
      this.#without = !use;
      return;
    }
    await conversations.update(conversation, { memory: use });
    await this.look(conversation);
  }

  /** The choice made before the first message went with the conversation that it starts. */
  adopted(): void {
    this.#without = false;
  }

  /** "Remember that..." was in a message: its line waits for an answer. */
  heard(conversation: number, { proposed, refused }: Heard): void {
    const why = explainCode(refused);
    if (why) toasts.show(why, "error");
    const chat = this.of(conversation) ?? { used: 0, without: false, proposed: [], kept: 0 };
    const known = new Set(chat.proposed.map((line) => line.id));
    this.#chats.set(conversation, { ...chat, proposed: [...chat.proposed, ...proposed.filter((line) => !known.has(line.id))] });
  }

  /** Keeps or throws away what was proposed. */
  async answer(answer: { keep?: number[]; drop?: number[] }): Promise<void> {
    await api.answer(answer);
    for (const id of [...(answer.keep ?? []), ...(answer.drop ?? [])]) this.#answered.add(id);
    for (const [id, chat] of this.#chats) {
      this.#chats.set(id, { ...chat, proposed: this.#open(chat.proposed) });
    }
    void this.load();
  }
}

export const memory = new Remembered();
