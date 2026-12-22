import { conversations } from "../api/endpoints";
import type { Conversation } from "../api/types";
import { Thread } from "./thread.svelte";

/** The list in the sidebar, and the conversation that is open. */
class Chats {
  list = $state<Conversation[]>([]);
  state = $state<"loading" | "ready" | "failed">("loading");
  current = $state.raw<Thread | null>(null);

  async load(): Promise<void> {
    try {
      this.list = await conversations.list();
      this.state = "ready";
    } catch {
      this.state = "failed";
    }
  }

  /** Counts what this page changed itself: a list asked before that is out of date. */
  #changes = 0;

  /** Looks for what others wrote. Without an answer, the list stays as it is. */
  async refresh(): Promise<void> {
    if (this.state !== "ready") return;
    const changes = this.#changes;
    const list = await conversations.list().catch(() => null);
    if (list && changes === this.#changes) this.list = list;
  }

  open(id: number): Thread {
    // What could not be read last time may have been opened since.
    if (this.current?.id !== id || !["loading", "ready"].includes(this.current.state)) {
      this.#leave();
      const writing = this.#writing.get(id);
      this.#writing.delete(id);
      this.current = writing?.busy ? writing : new Thread(id);
      if (this.current !== writing) void this.current.load();
    }
    return this.current;
  }

  close(): void {
    this.#leave();
    this.current = null;
  }

  /** Private conversations left while a reply was coming: this page still receives it, the server has nothing to show yet. */
  #writing = new Map<number, Thread>();

  #leave(): void {
    const thread = this.current;
    for (const [id, left] of this.#writing) if (!left.busy) this.#writing.delete(id);
    if (thread?.busy && !thread.live) this.#writing.set(thread.id, thread);
  }

  /** Opens a conversation to the members of its project, or closes it again. */
  async share(id: number, shared: boolean): Promise<void> {
    await conversations.update(id, { shared });
    this.#changes++;
    const item = this.find(id);
    if (item) item.shared = shared;
    const thread = this.current?.id === id ? this.current : null;
    if (thread?.head) thread.head = { ...thread.head, shared };
    // It may have changed hands, when its author is not in the project any more.
    void this.refresh();
  }

  /**
   * The title is given at creation: the server would otherwise store the
   * first words of the message in clear.
   */
  async create(title: string, project: number | null = null, memory = true): Promise<Thread> {
    const created = await conversations.create(title, project, memory);
    this.#changes++;
    this.list.unshift({ id: created.id, title, created_at: Date.now() / 1000, favorite: 0, project_id: project });
    const thread = new Thread(created.id);
    thread.state = "ready";
    this.#leave();
    this.current = thread;
    return thread;
  }

  find(id: number): Conversation | undefined {
    return this.list.find((conversation) => conversation.id === id);
  }

  async rename(id: number, title: string): Promise<void> {
    await conversations.update(id, { title });
    this.#changes++;
    const item = this.find(id);
    if (item) item.title = title;
  }

  async setFavorite(id: number, favorite: boolean): Promise<void> {
    await conversations.update(id, { favorite });
    this.#changes++;
    const item = this.find(id);
    if (item) item.favorite = favorite ? 1 : 0;
  }

  /** Into a project, or out of any with null. */
  async move(id: number, project: number | null): Promise<void> {
    await conversations.update(id, { project_id: project });
    this.#changes++;
    const item = this.find(id);
    if (item) item.project_id = project;
  }

  /** `forget`: also the lines of the memory that come from it. */
  async remove(id: number, forget = false): Promise<void> {
    await conversations.remove(id, forget);
    this.#changes++;
    this.list = this.list.filter((conversation) => conversation.id !== id);
    this.#writing.delete(id);
    if (this.current?.id === id) this.current = null;
  }
}

export const chats = new Chats();
