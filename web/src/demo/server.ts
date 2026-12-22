import { setTransport } from "../lib/api/client";
import type {
  Account,
  ApiMessage,
  Conversation,
  ConnectionInput,
  PersonalRule,
  ProjectDetail,
  ProjectInput,
  ProjectItem,
  ProjectMembers,
  ProjectsPolicy,
  ToolsPolicy,
  Share,
  TermListInfo,
  TermListInput,
  TermListPreview,
  UsageGroup,
} from "../lib/api/types";
import { PERSONAL } from "../lib/providers";
import { parseMasked, tokenType } from "../lib/tokens/parse";
import * as data from "./data";
import { calls, connectorRoutes, offeredTools } from "./connectors";
import { Masker } from "./mask";
import { forget, heard, memoryRoutes, remembers, sent } from "./memory";

/**
 * The server, simulated in the browser. Built only with VITE_DEMO=1, always
 * under a banner that says so. Nothing is sent anywhere and a reload forgets everything.
 */
const REPLY = [
  "Voici par où commencer.\n\n",
  "1. Vérifie que l'adresse indiquée répond depuis un autre poste.\n",
  "2. Compare la configuration avec celle d'une personne pour qui ça marche.\n",
  "3. Garde une trace du message d'erreur exact.\n\n",
  "*Réponse écrite d'avance pour la démonstration.*",
];

const state = {
  connections: data.connections(),
  personal: data.personalRules(),
  ldap: { ...data.ldap },
  oidc: { ...data.oidc },
  backend: "local",
  disabled: [] as string[],
  conversations: [...data.projectChats] as Conversation[],
  policy: { sharing: true, knowledge_tokens: 50_000 } as ProjectsPolicy,
  tools: { web: false, web_address: null, web_provider: false, code: false, code_ready: true } as ToolsPolicy,
  maskers: new Map<string, Masker>(),
  messages: {} as Record<string, ApiMessage[]>,
  /** Who follows each conversation: nobody else writes here, but the page works like with the server. */
  lines: {} as Record<string, Set<(name: string, data: unknown) => void>>,
  termLists: structuredClone(data.termLists),
  projects: data.projects(),
  items: data.projectItems(),
  members: data.projectMembers(),
  shares: [] as Share[],
  linked: new Set<string>(["claude"]),
  nextId: 1000,
};

/** The wizard starts on an empty server, the other screens on one that is in use. */
export function setFresh(fresh: boolean): void {
  state.connections = fresh ? [] : data.connections();
  state.personal = fresh ? [] : data.personalRules();
  state.oidc = fresh
    ? { enabled: false, name: "", issuer: "", client_id: "", client_secret: "", admin_group: "" }
    : { ...data.oidc };
}

/** A few words stand for the dictionaries of the server. */
const ORDINARY: Record<string, string> = { orange: "common_word", lyon: "place", pierre: "first_name" };

/** The pages of the demonstration carry no reader of Office files: their text is simulated. */
async function readFile(file: File) {
  const plain = /[.](txt|md|log|csv|tsv|json)$/i.test(file.name);
  return {
    text: plain ? await file.text() : "Texte du fichier, simulé.",
    notes: plain ? [] : [{ note: "pictures_not_read", pages: [] }],
  };
}

function previewList(text: string, category: string): TermListPreview {
  const lines = text.split("\n").map((line) => line.trim()).filter(Boolean);
  const all = lines.filter((line, index) => lines.findIndex((one) => one.toLowerCase() === line.toLowerCase()) === index);
  const aside = all.filter((term) => ORDINARY[term.toLowerCase()] || term.length < 3);
  const terms = all.filter((term) => !aside.includes(term));
  return {
    terms: terms.length,
    categories: terms.length ? { [category]: terms.length } : {},
    duplicates: lines.length - all.length,
    short_forms: 0,
    set_aside: aside.map((term) => ({ term, reason: ORDINARY[term.toLowerCase()] ?? "too_short" })),
    set_aside_count: aside.length,
    ignored_columns: 0,
    examples: terms.slice(0, 5),
  };
}

function storeList(id: number, { name, text, category, keep }: TermListInput) {
  const terms = previewList(text, category).terms + keep.length;
  const list: TermListInfo = { id, name, kind: "import", terms, updated_by: "camille.roux", updated_at: Date.now() / 1000 };
  state.termLists.lists = [list, ...state.termLists.lists.filter((item) => item.id !== id)];
  return { id, terms };
}

function account(): Account {
  const allowed = state.personal.filter((rule) => rule.enabled).map((rule) => rule.provider);
  const linked = (id: string) => state.linked.has(id) && allowed.includes(id);
  return {
    username: "camille.roux",
    role: "admin",
    linked: linked("claude"),
    claude_link_method: linked("claude") ? "api_key" : null,
    gemini_linked: linked("gemini"),
    vertex_linked: linked("vertex"),
    bedrock_linked: linked("bedrock"),
    openai_linked: linked("openai"),
    mistral_linked: linked("mistral"),
    azure_linked: linked("azure"),
    personal_allowed: PERSONAL.map((provider) => provider.id).filter((id) => allowed.includes(id)),
    personal_disabled: PERSONAL.map((provider) => provider.id).filter((id) => state.linked.has(id) && !allowed.includes(id)),
    groups: ["Développement"],
  };
}

function models() {
  const me = account();
  const usable = (source?: string) => (source === "company" ? state.connections.length > 0 : me.linked);
  const groups = data.catalog.map((group) => ({ ...group, models: group.models.filter((model) => usable(model.source)) }));
  return { catalog: groups.filter((group) => group.models.length) };
}

function createConnection(input: ConnectionInput) {
  const secret = Object.values(input.credentials ?? {}).at(-1) ?? "";
  const refused = /refus/i.test(secret);
  const created = {
    id: state.nextId++,
    provider: input.provider,
    name: input.name,
    hint: secret.slice(-4),
    is_default: state.connections.length === 0,
    models: input.models,
    groups: input.groups,
    state: refused ? ("revoked" as const) : ("ok" as const),
    detail: "",
    checked_at: Date.now() / 1000,
  };
  state.connections = [...state.connections, created];
  return { ...created, test: refused ? { ok: false, code: "invalid_credentials" } : { ok: true } };
}

function updateConnection(id: number, input: Partial<ConnectionInput>) {
  const { credentials, ...changes } = input;
  state.connections = state.connections.map((item) =>
    item.id === id
      ? { ...item, ...changes, ...(credentials ? { state: "ok", hint: Object.values(credentials).at(-1)!.slice(-4) } : {}) }
      : item,
  );
  return state.connections.find((item) => item.id === id);
}

/** Like the server: a code that the application explains. */
const problem = (status: number, code: string) =>
  new Response(JSON.stringify({ code }), { status, headers: { "content-type": "application/json" } });

function masker(conversation: string): Masker {
  if (conversation === "0") return new Masker();
  if (!state.maskers.has(conversation)) state.maskers.set(conversation, new Masker());
  return state.maskers.get(conversation)!;
}

function store(conversation: string, role: ApiMessage["role"], content: string, masked: string, knowledge: ApiMessage["knowledge"] = null) {
  const message: ApiMessage = {
    id: state.nextId++, role, author: "camille.roux", content, anonymized_content: masked, created_at: Date.now() / 1000, provider: null, model: null, knowledge,
  };
  (state.messages[conversation] ??= []).push(message);
  return message;
}

const tell = (conversation: string, name: string, data: unknown) => state.lines[conversation]?.forEach((line) => line(name, data));

function follow(id: string, after: number): Response {
  const conversation = state.conversations.find((item) => item.id === Number(id));
  if (!conversation?.shared) return problem(404, "not_found");
  const encoder = new TextEncoder();
  const lines = (state.lines[id] ??= new Set());
  let line: (name: string, data: unknown) => void;
  const body = new ReadableStream<Uint8Array>({
    start(controller) {
      line = (name, data) => controller.enqueue(encoder.encode(`event: ${name}\ndata: ${JSON.stringify(data)}\n\n`));
      lines.add(line);
      line("conversation", { title: conversation.title, author: "camille.roux", project_id: conversation.project_id, shared: true, joint: true, keeper: true });
      for (const message of state.messages[id] ?? []) if (message.id! > after) line("message", message);
      line("ready", {});
    },
    cancel: () => void lines.delete(line),
  });
  return new Response(body, { headers: { "content-type": "text/event-stream" } });
}

/** The reply comes to everybody who follows. */
function post(id: string, content: string) {
  const question = store(id, "user", content, masker(id).mask(content));
  tell(id, "message", question);
  void (async () => {
    tell(id, "writing", { asker: "camille.roux", question: question.id, text: "" });
    for (const more of REPLY) {
      await wait(260);
      tell(id, "writing", { more });
    }
    tell(id, "message", store(id, "assistant", REPLY.join(""), REPLY.join("")));
    tell(id, "writing", null);
  })();
  return { id: question.id, user_message_anonymized: question.anonymized_content };
}

function stream(conversation: string, content: string): Response {
  const own = masker(conversation);
  const masked = own.mask(content);
  const encoder = new TextEncoder();
  const used = state.items[String(state.conversations.find((c) => c.id === Number(conversation))?.project_id)] ?? [];
  const knowledge = used.length ? { mode: "whole" as const, items: used.map(({ id, name }) => ({ id, name, extracts: 1 })) } : null;
  const body = new ReadableStream<Uint8Array>({
    async start(controller) {
      const emit = (event: unknown) => controller.enqueue(encoder.encode(`data: ${JSON.stringify(event)}\n\n`));
      let text = "";
      const steps = await calls(conversation, content, own, () => state.nextId++, (now) => emit({ text, steps: now }));
      const chat = chatOf(conversation);
      const memory = sent(chat);
      const remember = heard(chat, content);
      for (const part of REPLY) {
        await wait(260);
        text += part;
        emit({ text, steps });
      }
      store(conversation, "user", content, masked);
      Object.assign(store(conversation, "assistant", text, text, knowledge), { memory, steps });
      emit({ done: true, text, text_anonymized: text, user_message_anonymized: masked, knowledge, memory, remember, steps });
      controller.close();
    },
  });
  return new Response(body, { headers: { "content-type": "text/event-stream" } });
}

const chatOf = (id: string) => state.conversations.find((chat) => chat.id === Number(id));
const projectOf = (id: string) => state.projects.find((project) => project.id === Number(id));

/** Also counts the documents again. */
function changeProject(id: string, changes: Partial<ProjectDetail>): ProjectDetail | Response {
  const items = state.items[id] ?? [];
  const counted = { items: items.length, tokens: items.reduce((sum, item) => sum + item.tokens, 0) };
  state.projects = state.projects.map((project) => (project.id === Number(id) ? { ...project, ...changes, ...counted } : project));
  return projectOf(id) ?? problem(404, "not_found");
}

function addItem(id: string, given: Pick<ProjectItem, "kind" | "name" | "content">): ProjectItem {
  const size = given.content?.length ?? 0;
  const added = { ...given, id: state.nextId++, size, tokens: Math.ceil(size / 3), created_by: "camille.roux", created_at: Date.now() / 1000 };
  state.items[id] = [...(state.items[id] ?? []), added];
  changeProject(id, {});
  return added;
}

/** Like the server: nothing until the person chooses. */
function demoPreferences(): Record<string, string> {
  const language = localStorage.getItem("demo-language");
  return language ? { language } : {};
}

function newShare(title: string | null): Share {
  const now = Date.now() / 1000;
  const share: Share = {
    share_code: `demo-${state.nextId++}`,
    title,
    files: [],
    anonymized_preview: "",
    created_at: now,
    expires_at: now + 86_400,
    uses: 0,
    last_used_at: null,
    export_allowed: false,
    status: "active",
  };
  state.shares.unshift(share);
  return share;
}

const shareOf = (code: string) => state.shares.find((share) => share.share_code === code) ?? newShare(null);

const tokensOf = (text: string) => parseMasked(text).flatMap((part) => (part.kind === "token" ? [part.token] : []));

function countTypes(text: string): Record<string, number> {
  const counts: Record<string, number> = {};
  for (const token of tokensOf(text)) counts[tokenType(token)] = (counts[tokenType(token)] ?? 0) + 1;
  return counts;
}

const base64 = (text: string) => btoa(String.fromCharCode(...new TextEncoder().encode(text)));

type Handler = (body: never, id: string, query: URLSearchParams) => unknown;

const routes: [method: string, path: RegExp, handler: Handler][] = [
  ["GET", /^\/api\/auth\/methods$/, () => ({ password: true, oidc: { name: "Entra ID" } })],
  ["GET", /^\/api\/account$/, account],
  ["GET", /^\/api\/features$/, () => ({ chat_files: true, project_files: true, share_files: true, memory: remembers(), tools: offeredTools() })],
  ["GET", /^\/api\/preferences$/, demoPreferences],
  ["POST", /^\/api\/preferences$/, (body: Record<string, string>) => {
    if (body.language) localStorage.setItem("demo-language", body.language);
    return body;
  }],
  ["GET", /^\/api\/models$/, models],
  ["GET", /^\/api\/conversations$/, () => state.conversations],
  ["POST", /^\/api\/conversations$/, ({ title, project_id = null, memory = true }: { title: string; project_id?: number | null; memory?: boolean }) => {
    const created = { id: state.nextId++, title, created_at: Date.now() / 1000, favorite: 0, project_id, without_memory: !memory };
    state.conversations.unshift(created);
    return created;
  }],
  ["POST", /^\/api\/conversations\/(\d+)\/anonymize-preview$/, async ({ content }: { content: string }, id) => {
    await wait(180);
    return { anonymized: masker(id).mask(content) };
  }],
  ["POST", /^\/api\/conversations\/(\d+)\/messages\/stream$/, ({ content }: { content: string }, id) => stream(id, content)],
  ["GET", /^\/api\/conversations\/(\d+)\/messages$/, (_body, id) => state.messages[id] ?? []],
  ["GET", /^\/api\/conversations\/(\d+)\/events$/, (_body, id, query) => follow(id, Number(query.get("after")))],
  ["POST", /^\/api\/conversations\/(\d+)\/messages$/, ({ content }: { content: string }, id) => post(id, content)],
  ["PATCH", /^\/api\/conversations\/(\d+)$/, ({ memory, ...changes }: { memory?: boolean }, id) => {
    const all = { ...changes, ...(memory !== undefined && { without_memory: !memory }) };
    state.conversations = state.conversations.map((c) => (c.id === Number(id) ? { ...c, ...all } : c));
    return { ok: true };
  }],
  ["DELETE", /^\/api\/conversations\/(\d+)$/, (_body, id, query) => {
    state.conversations = state.conversations.filter((c) => c.id !== Number(id));
    forget(Number(id), query.get("memory") === "true");
    return { ok: true };
  }],
  ...memoryRoutes(() => state.projects, chatOf),
  ...connectorRoutes,
  ["GET", /^\/api\/projects$/, () => state.projects],
  ["POST", /^\/api\/projects$/, (input: ProjectInput) => {
    const now = Date.now() / 1000;
    const created = {
      id: state.nextId++,
      name: "",
      description: "",
      instructions: "",
      owner: "camille.roux",
      starred: false,
      archived: false,
      ...input,
      role: "owner" as const,
      shared: false,
      items: 0,
      tokens: 0,
      knowledge_tokens: 50_000,
      created_at: now,
      updated_at: now,
    };
    state.projects = [created, ...state.projects];
    return created;
  }],
  ["GET", /^\/api\/projects\/(\d+)$/, (_body, id) => projectOf(id) ?? problem(404, "not_found")],
  ["PATCH", /^\/api\/projects\/(\d+)$/, (changes: ProjectInput, id) => changeProject(id, changes)],
  ["DELETE", /^\/api\/projects\/(\d+)$/, (_body, id) => {
    state.projects = state.projects.filter((p) => p.id !== Number(id));
    state.conversations = state.conversations.map((c) => (c.project_id === Number(id) ? { ...c, project_id: null } : c));
    return { ok: true };
  }],
  ["GET", /^\/api\/projects\/(\d+)\/items$/, (_body, id) => state.items[id] ?? []],
  ["POST", /^\/api\/projects\/(\d+)\/items$/, ({ name, content }: { name: string; content: string }, id) =>
    addItem(id, { kind: "text", name, content })],
  ["POST", /^\/api\/projects\/(\d+)\/files$/, async (form: FormData, id) => {
    const file = form.get("file") as File;
    const { text, notes } = await readFile(file);
    return { ...addItem(id, { kind: "file", name: file.name, content: text }), notes };
  }],
  // A file joined to a message: its text goes in the message, nothing is kept.
  ["POST", /^\/api\/files\/extract$/, (form: FormData) => readFile(form.get("file") as File)],
  ["GET", /^\/api\/projects\/\d+\/items\/(\d+)$/, (_body, id) =>
    Object.values(state.items).flat().find((item) => item.id === Number(id)) ?? problem(404, "not_found")],
  ["DELETE", /^\/api\/projects\/\d+\/items\/(\d+)$/, (_body, id) => {
    for (const [key, items] of Object.entries(state.items)) {
      state.items[key] = items.filter((item) => item.id !== Number(id));
      changeProject(key, {});
    }
    return { ok: true };
  }],
  ["GET", /^\/api\/projects\/(\d+)\/members$/, (_body, id) => state.members[id] ?? { everyone: null, members: [] }],
  ["PUT", /^\/api\/projects\/(\d+)\/members$/, (members: ProjectMembers, id) => {
    if (members.members.some(({ username }) => !data.users.some((user) => user.username === username))) return problem(400, "unknown_user");
    state.members[id] = members;
    changeProject(id, { shared: members.everyone !== null || members.members.length > 0 });
    return members;
  }],
  ["PUT", /^\/api\/projects\/(\d+)\/owner$/, ({ username }: { username: string }, id) => {
    if (!data.users.some((user) => user.username === username)) return problem(400, "unknown_user");
    changeProject(id, { owner: username, role: "edit", shared: true });
    return { ok: true, lost_terms: 2 };
  }],
  ["GET", /^\/api\/projects\/(\d+)\/chats$/, (_body, id) =>
    state.conversations.filter((conversation) => conversation.project_id === Number(id))],
  ["POST", /^\/api\/projects\/(\d+)\/leave$/, (_body, id) => {
    if (state.members[id]?.everyone) return problem(409, "shared_with_everyone");
    state.projects = state.projects.filter((p) => p.id !== Number(id));
    return { ok: true };
  }],
  // The simulated AI only uses connectors: the conversations do not offer the rest.
  ["GET", /^\/api\/admin\/tools$/, () => state.tools],
  ["POST", /^\/api\/admin\/tools$/, (policy: Partial<ToolsPolicy>) => Object.assign(state.tools, policy)],
  ["POST", /^\/api\/admin\/tools\/test-search$/, () => ({ results: 10 })],
  ["GET", /^\/api\/admin\/projects$/, () =>
    state.projects.map(({ id, owner, shared, created_at, updated_at }) => ({
      id,
      owner,
      shared,
      members: state.members[id]?.members.length ?? 0,
      items: state.items[id]?.length ?? 0,
      created_at,
      updated_at,
    })),
  ],
  ["PUT", /^\/api\/admin\/projects\/(\d+)\/owner$/, ({ username }: { username: string }, id) => {
    Object.assign(state.projects.find((project) => project.id === Number(id))!, { owner: username });
    return { ok: true, lost_terms: 0 };
  }],
  ["GET", /^\/api\/admin\/projects-policy$/, () => state.policy],
  ["POST", /^\/api\/admin\/projects-policy$/, (changes: Partial<ProjectsPolicy>) => Object.assign(state.policy, changes)],
  ["GET", /^\/api\/mapping-share$/, () => state.shares],
  ["POST", /^\/api\/mapping-share$/, ({ content, title = null, share_code }: { content: string; title?: string | null; share_code?: string }) => {
    const share = share_code ? shareOf(share_code) : newShare(title);
    const anonymized = masker(share.share_code).mask(content);
    share.anonymized_preview ||= anonymized.slice(0, 120);
    return { ...share, anonymized };
  }],
  // Only texts: the pages of the demonstration carry no reader of Office files.
  ["POST", /^\/api\/mapping-share\/file$/, async (form: FormData) => {
    const file = form.get("file") as File;
    if (!/\.(txt|md|log|csv|tsv|json)$/i.test(file.name)) return problem(400, "file_unsupported");
    const given = form.get("share_code") as string | null;
    const share = given ? shareOf(given) : newShare((form.get("title") as string) || null);
    const anonymized = masker(share.share_code).mask(await file.text());
    share.anonymized_preview ||= anonymized.slice(0, 120);
    share.files.push(file.name);
    return {
      share_code: share.share_code,
      anonymized,
      cut: false,
      detected: countTypes(anonymized),
      file: base64(anonymized),
      mime: "text/plain",
      removed: [],
      notes: [],
    };
  }],
  ["POST", /^\/api\/mapping-share\/restore-file$/, async (form: FormData) => {
    const file = form.get("file") as File;
    const code = form.get("share_code") as string;
    if (!state.maskers.has(code)) return problem(404, "not_found");
    const text = await file.text();
    const restored = new Set(tokensOf(text)).size;
    const whole = masker(code).restore(text);
    const names = shareOf(code).files;
    return { file: base64(whole), mime: "text/plain", name: names[0] ?? file.name, removed: [], restored, missing: [], unknown: tokensOf(whole) };
  }],
  ["POST", /^\/api\/mapping-share\/translate$/, ({ share_code, text }: { share_code: string; text: string }) =>
    state.maskers.has(share_code) ? { text: masker(share_code).restore(text) } : problem(404, "not_found"),
  ],
  ["DELETE", /^\/api\/account\/(\w+)\/link$/, (_body, id) => ({ ok: state.linked.delete(id) })],
  ["DELETE", /^\/api\/account\/link$/, () => ({ ok: state.linked.delete("claude") })],
  ["POST", /^\/api\/account\/(\w+)\/(?:link|api-key)$/, (_body, id) => ({ ok: Boolean(state.linked.add(id)) })],

  ["GET", /^\/api\/setup\/status$/, () => ({ needed: false, step: null })],
  ["POST", /^\/api\/setup\/step$/, () => ({ ok: true })],
  ["POST", /^\/api\/setup\/admin$/, async ({ code }: { code: string }) => {
    await wait(400);
    return /^0+$/.test(code) ? problem(403, "wrong_setup_code") : { ok: true };
  }],
  ["GET", /^\/api\/admin\/health$/, () => data.health(state.connections[0]?.name ?? "Comptes personnels")],

  ["GET", /^\/api\/admin\/connections$/, () => state.connections],
  ["GET", /^\/api\/admin\/managed-settings$/, () => data.managedFiles],
  ["POST", /^\/api\/admin\/connections$/, async (input: ConnectionInput) => {
    await wait(700);
    return createConnection(input);
  }],
  ["PATCH", /^\/api\/admin\/connections\/(\w+)$/, async (input: Partial<ConnectionInput>, id) => {
    await wait(500);
    return updateConnection(Number(id), input);
  }],
  ["DELETE", /^\/api\/admin\/connections\/(\w+)$/, (_body, id) => {
    state.connections = state.connections.filter((item) => item.id !== Number(id));
    return { ok: true };
  }],
  ["POST", /^\/api\/admin\/connections\/(\w+)\/test$/, async (_body, id) => {
    await wait(600);
    const ok = state.connections.find((item) => item.id === Number(id))?.state === "ok";
    return ok ? { ok } : { ok, code: "invalid_credentials" };
  }],
  ["POST", /^\/api\/admin\/connections\/(\w+)\/default$/, (_body, id) => {
    state.connections = state.connections.map((item) => ({ ...item, is_default: item.id === Number(id) }));
    return { ok: true };
  }],
  ["GET", /^\/api\/admin\/connection-policy$/, () => ({ personal: state.personal })],
  ["POST", /^\/api\/admin\/connection-policy$/, ({ personal, stored }: { personal: PersonalRule[]; stored: string }) => {
    if (stored === "delete") for (const rule of personal) if (!rule.enabled) state.linked.delete(rule.provider);
    state.personal = personal;
    return { personal };
  }],
  ["GET", /^\/api\/admin\/usage$/, (_body, _id, query) => {
    const scale = Number(Date.parse(query.get("to")!) - Date.parse(query.get("from")!)) / 86_400_000 / 30;
    return data.usage[(query.get("group_by") ?? "user") as UsageGroup].map((row) => ({
      ...row,
      requests: Math.round(row.requests * scale),
      input_tokens: Math.round(row.input_tokens * scale),
      output_tokens: Math.round(row.output_tokens * scale),
    }));
  }],

  ["GET", /^\/api\/admin\/oidc-config$/, () => state.oidc],
  ["GET", /^\/api\/admin\/ldap-config$/, () => state.ldap],
  ["GET", /^\/api\/admin\/auth-backend$/, () => ({ backend: state.backend })],
  ["POST", /^\/api\/admin\/auth-backend$/, ({ backend }: { backend: string }) => {
    state.backend = backend;
    return { ok: true };
  }],
  ["POST", /^\/api\/admin\/(?:ldap|oidc)-config\/test$/, async (body: Record<string, string>) => {
    await wait(700);
    const address = body.LDAP_SERVER ?? body.issuer ?? "";
    return /example|local|microsoft|google/.test(address) ? { ok: true } : { ok: false, code: body.LDAP_SERVER === undefined ? "sso_unreachable" : "ldap_unreachable" };
  }],
  ["GET", /^\/api\/admin\/term-lists$/, () => state.termLists],
  ["POST", /^\/api\/admin\/term-lists\/preview$/, ({ text, category }: TermListInput) => previewList(text, category)],
  ["POST", /^\/api\/admin\/term-lists$/, (list: TermListInput) => storeList(state.nextId++, list)],
  ["PUT", /^\/api\/admin\/term-lists\/directory$/, async (choice: { people: boolean; groups: boolean }) => {
    await wait(400);
    Object.assign(state.termLists.directory, choice);
    const others = state.termLists.lists.filter((list) => list.kind === "import");
    const names = choice.people || choice.groups ? data.termLists.lists.filter((list) => list.kind === "directory") : [];
    state.termLists.lists = [...others, ...names];
    return { ok: true };
  }],
  ["PUT", /^\/api\/admin\/term-lists\/(\d+)$/, (list: TermListInput, id) => storeList(Number(id), list)],
  ["DELETE", /^\/api\/admin\/term-lists\/(\d+)$/, (_body, id) => {
    state.termLists.lists = state.termLists.lists.filter((list) => list.id !== Number(id));
    return { ok: true };
  }],
  ["GET", /^\/api\/admin\/users$/, () => data.users],
  ["GET", /^\/api\/admin\/audit-log$/, () => data.audit],
  ["GET", /^\/api\/admin\/entity-settings$/, () => ({ available: data.entities, disabled: state.disabled })],
  ["POST", /^\/api\/admin\/entity-settings$/, ({ disabled }: { disabled: string[] }) => {
    state.disabled = disabled;
    return { ok: true };
  }],

  ["GET", /^\/api\/activity$/, () => data.activity.filter((item) => item.user === "camille.roux")],
  ["GET", /^\/api\/admin\/activity$/, () => data.activity],
  ["GET", /^\/api\/extension\/meta$/, () => ({ version: "1.0.0", available: false, filename: "" })],

  // Lists that stay empty, and changes that have no effect here.
  ["GET", /^\/api\//, () => []],
  ["POST", /^\/api\//, () => ({ ok: true })],
  ["PATCH", /^\/api\//, () => ({ ok: true })],
  ["DELETE", /^\/api\//, () => ({ ok: true })],
];

const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

async function respond(url: string, init: RequestInit): Promise<Response> {
  const { pathname, searchParams } = new URL(url, location.origin);
  const method = init.method ?? "GET";
  for (const [verb, path, handler] of routes) {
    const match = verb === method ? path.exec(pathname) : null;
    if (!match) continue;
    const body = (typeof init.body === "string" ? JSON.parse(init.body) : init.body) as never;
    const result = await handler(body, match[1] ?? "", searchParams);
    return result instanceof Response ? result : new Response(JSON.stringify(result));
  }
  return problem(404, "not_found");
}

export function install(): void {
  setTransport(respond);
}
