import { SvelteMap } from "svelte/reactivity";
import { connectors, conversations } from "../api/endpoints";
import type { Connector, OfferedTools, ToolChoice } from "../api/types";

const OFF: ToolChoice = { web: false, code: false, trusted: false, connectors: [] };

/** The tools that the company offers, and those that this person turned on in each conversation. */
class Tools {
  offered = $state.raw<OfferedTools | null>(null);
  /** The services that the company opened, with the accounts of this person. */
  connectors = $state.raw<Connector[]>([]);
  #choices = new SvelteMap<number, ToolChoice>();

  get any(): boolean {
    return Boolean(this.offered?.web || this.offered?.code || this.offered?.connectors);
  }

  /** Those that can serve in a conversation. */
  get usable(): Connector[] {
    return this.connectors.filter((connector) => connector.open && connector.connected);
  }

  /** Conversation 0 is a new one. What the company closed since counts as off. */
  of(conversation: number): ToolChoice {
    const { web, code, trusted, connectors } = this.#choices.get(conversation) ?? OFF;
    return {
      web: web && Boolean(this.offered?.web),
      code: code && Boolean(this.offered?.code),
      trusted,
      connectors: (connectors ?? []).filter((id) => this.usable.some((connector) => connector.id === id)),
    };
  }

  async findConnectors(): Promise<void> {
    this.connectors = await connectors.list().catch(() => this.connectors);
  }

  async load(conversation: number): Promise<void> {
    if (!conversation || !this.any || this.#choices.has(conversation)) return;
    const choice = await conversations.tools(conversation).catch(() => null);
    if (choice && !this.#choices.has(conversation)) this.#choices.set(conversation, choice);
  }

  /** The server takes back the trust in programs by itself: the page must not go on showing it. */
  async recheck(conversation: number): Promise<void> {
    if (!this.#choices.get(conversation)?.trusted) return;
    const choice = await conversations.tools(conversation).catch(() => null);
    if (choice) this.#choices.set(conversation, choice);
  }

  async change(conversation: number, changes: Partial<ToolChoice>): Promise<void> {
    const before = this.#choices.get(conversation) ?? OFF;
    this.#choices.set(conversation, { ...before, ...changes });
    if (!conversation) return;
    try {
      await conversations.setTools(conversation, changes);
    } catch (error) {
      this.#choices.set(conversation, before);
      throw error;
    }
  }

  /** What was chosen before the first message goes with the conversation it starts. */
  async adopt(conversation: number): Promise<void> {
    const choice = this.of(0);
    if (choice.web || choice.code || choice.connectors.length) await this.change(conversation, choice);
    this.#choices.delete(0);
  }
}

export const tools = new Tools();
