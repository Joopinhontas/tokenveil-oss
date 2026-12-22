import { ApiError, setUnauthorizedHandler } from "../api/client";
import { account, auth, features, preferences, setup } from "../api/endpoints";
import type {
  Account,
  AuthMethods,
  CatalogGroup,
  Preferences,
  ProviderId,
  SetupStatus,
  Source,
} from "../api/types";
import { i18n } from "../i18n/index.svelte";
import { projects } from "./projects.svelte";
import { memory } from "./memory.svelte";
import { tools } from "./tools.svelte";
import { leave } from "./unsaved";

export type Phase = "loading" | "unreachable" | "setup" | "login" | "ready";

export interface ModelChoice {
  provider: ProviderId;
  model: string;
  source: Source;
  /** Which contract, when the company has several with the same provider. */
  connection?: number | null;
}

const MODEL_KEY = "model";
/** Set while the installation is not finished. */
const SETUP_KEY = "setup";
const LEGACY_KEY = "show_legacy_models";

class Session {
  phase = $state<Phase>("loading");
  expired = $state(false);
  account = $state.raw<Account | null>(null);
  prefs = $state.raw<Preferences>({});
  catalog = $state.raw<CatalogGroup[]>([]);
  catalogLoaded = $state(false);
  methods = $state.raw<AuthMethods | null>(null);
  setup = $state.raw<SetupStatus | null>(null);
  /** True when a file can be joined to a message. */
  chatFiles = $state(false);
  /** False when a project only takes texts. */
  readsFiles = $state(true);
  /** Files can be masked for an AI in another tab. */
  copiesFiles = $state(false);
  #choice = $state.raw<ModelChoice | null>(readChoice());
  #choiceAmong = $state.raw<ModelChoice | null>(null);
  /** Whose conversations, drafts and projects this page holds in memory. */
  #holds: string | null = null;

  constructor() {
    setUnauthorizedHandler(() => {
      if (this.phase === "ready") this.expired = true;
      // The wizard asks for the password itself and stays at its step.
      if (this.phase === "setup") this.account = null;
      else void this.showLogin();
    });
  }

  get isAdmin(): boolean {
    return this.account?.role === "admin";
  }

  get displayName(): string {
    return this.prefs.display_name?.trim() || this.account?.username || "";
  }

  /** The chosen model. Null when only the other contract could answer: the person decides, never the app. */
  get choice(): ModelChoice | null {
    return this.#pick(() => true, this.#choice);
  }

  /**
   * The same where several people write. A personal account never answers there,
   * so only the company can pay: there is nothing to decide first.
   */
  get companyChoice(): ModelChoice | null {
    const company = (choice: ModelChoice) => choice.source === "company";
    const all = this.#pick(company, null);
    return this.#pick(company, this.#choiceAmong ?? this.#choice) ?? all;
  }

  #pick(offered: (choice: ModelChoice) => boolean, wanted: ModelChoice | null): ModelChoice | null {
    const choices = this.catalog
      .flatMap((group) =>
        group.models.map((model) => ({
          provider: group.provider,
          model: model.id,
          source: sourceOf(group, model),
          connection: group.connection_id ?? null,
        })),
      )
      .filter(offered);
    if (!wanted) return choices[0] ?? null;
    const same = choices.filter((c) => c.connection === (wanted.connection ?? null));
    return (
      same.find((c) => c.provider === wanted.provider && c.model === wanted.model && c.source === wanted.source) ??
      choices.find((c) => c.provider === wanted.provider && c.model === wanted.model && c.source === wanted.source) ??
      choices.find((c) => c.provider === wanted.provider && c.source === wanted.source) ??
      choices.find((c) => c.source === wanted.source) ??
      null
    );
  }

  /** User names ignore the case, like the server. */
  isMe(username: string | undefined): boolean {
    return username?.toLowerCase() === this.account?.username.toLowerCase();
  }

  /** The model behind a choice. */
  modelOf(choice: ModelChoice | null): CatalogGroup["models"][number] | undefined {
    const same = (group: CatalogGroup) =>
      group.provider === choice?.provider && (group.connection_id ?? null) === (choice.connection ?? null);
    return this.catalog.find(same)?.models.find((model) => model.id === choice?.model);
  }

  get hasCompanyContract(): boolean {
    return this.catalog.some((group) => group.models.some((model) => sourceOf(group, model) === "company"));
  }

  /** True when the server says which contract answers for each model. */
  get catalogHasSources(): boolean {
    return this.catalog.some((group) => group.source ?? group.models.some((model) => model.source !== undefined));
  }

  /** Providers this person may connect, or null when the server sets no limit. */
  get personalAllowed(): ProviderId[] | null {
    return this.account?.personal_allowed ?? null;
  }

  get canConnectAccounts(): boolean {
    return this.personalAllowed === null || this.personalAllowed.length > 0;
  }

  get showOldModels(): boolean {
    return localStorage.getItem(LEGACY_KEY) === "true";
  }

  async start(): Promise<void> {
    this.phase = "loading";
    try {
      await this.#load();
    } catch (error) {
      if (!(error instanceof ApiError && error.status === 401)) this.phase = "unreachable";
    }
  }

  async #load(): Promise<void> {
    // One after the other: without a session, the second call would only fail again.
    const current = await account.get();
    if (this.#holds && this.#holds !== current.username) return this.#startOver();
    const prefs = await preferences.get();
    this.#holds = current.username;
    this.account = current;
    this.prefs = prefs;
    await i18n.follow(prefs.language);
    applyTheme(prefs.theme);
    if (this.isAdmin && localStorage.getItem(SETUP_KEY) && (await this.#setupNeeded())) return;
    this.phase = "ready";
    this.expired = false;
    void this.refreshModels();
    void this.findFeatures();
  }

  /**
   * Somebody else signed in on a page that a session left open. Loading it again is the only way to
   * be sure that nothing of the one before is left. The sign-in form stays busy meanwhile.
   */
  #startOver(): Promise<never> {
    leave();
    location.hash = "";
    location.reload();
    return new Promise(() => {});
  }

  /** What this server does not offer is not shown at all. */
  async findFeatures(): Promise<void> {
    void projects.load();
    const offered = await features().catch(() => null);
    this.readsFiles = offered?.project_files ?? true;
    this.copiesFiles = offered?.share_files ?? false;
    memory.allowed = offered?.memory ?? false;
    if (offered?.memory !== undefined) void memory.load();
    tools.offered = offered?.tools ?? null;
    if (tools.offered?.connectors) void tools.findConnectors();
    else tools.connectors = [];
    // A server without the list of features is the first version, which reads them.
    this.chatFiles = offered === null || offered.chat_files === true;
  }

  async showLogin(): Promise<void> {
    this.account = null;
    try {
      if (await this.#setupNeeded()) return;
      this.methods = await auth.methods();
    } catch {
      // The password form still works without this information.
    }
    this.phase = "login";
  }

  /** A wizard left halfway opens again at the same step, signed in or not. */
  async #setupNeeded(): Promise<boolean> {
    const status = await setup.status().catch(() => null);
    if (!status?.needed) {
      localStorage.removeItem(SETUP_KEY);
      return false;
    }
    localStorage.setItem(SETUP_KEY, "true");
    this.setup = status;
    this.phase = "setup";
    return true;
  }

  /** After the first step of the wizard, which opens a session. */
  async identify(): Promise<void> {
    this.account = await account.get();
  }

  async login(username: string, password: string): Promise<void> {
    await auth.login(username, password);
    await this.#load();
  }

  async logout(): Promise<void> {
    await auth.logout();
    leave();
    location.hash = "";
    location.reload();
  }

  async refreshAccount(): Promise<void> {
    this.account = await account.get();
    await this.refreshModels();
  }

  async refreshModels(): Promise<void> {
    try {
      this.catalog = (await account.models(this.showOldModels)).catalog;
    } finally {
      this.catalogLoaded = true;
    }
  }

  /** `among`: where several people write. It must not replace a personal account everywhere else. */
  choose(choice: ModelChoice, among = false): void {
    if (among && this.#choice?.source === "personal") {
      this.#choiceAmong = choice;
      return;
    }
    this.#choice = choice;
    localStorage.setItem(MODEL_KEY, JSON.stringify(choice));
  }

  setShowOldModels(show: boolean): void {
    localStorage.setItem(LEGACY_KEY, String(show));
    void this.refreshModels();
  }

  async setPrefs(changes: Record<string, string | boolean>): Promise<void> {
    const before = this.prefs;
    const strings = Object.fromEntries(Object.entries(changes).map(([key, value]) => [key, String(value)]));
    this.prefs = { ...before, ...strings };
    if ("theme" in strings) applyTheme(strings.theme);
    try {
      await preferences.set(changes);
    } catch (error) {
      this.prefs = before;
      applyTheme(before.theme);
      throw error;
    }
  }
}

/** Who pays for a model. */
export function sourceOf(group: CatalogGroup, model: CatalogGroup["models"][number]): Source {
  return model.source ?? group.source ?? "personal";
}

function readChoice(): ModelChoice | null {
  try {
    return JSON.parse(localStorage.getItem(MODEL_KEY) ?? "null") as ModelChoice | null;
  } catch {
    return null;
  }
}

/** Kept in the browser too, for public/theme.js to read before the first paint. */
export function applyTheme(theme: string | undefined): void {
  if (theme === "dark" || theme === "light") {
    document.documentElement.dataset.theme = theme;
    localStorage.setItem("theme", theme);
  } else {
    delete document.documentElement.dataset.theme;
    localStorage.removeItem("theme");
  }
}

export const session = new Session();
