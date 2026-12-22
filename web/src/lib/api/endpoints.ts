import { ApiError, fileForm, get, getOptional, request, sendLast, send } from "./client";
import { readEvents, readFrames } from "./sse";
import type * as T from "./types";

const id = encodeURIComponent;

export const auth = {
  login: (username: string, password: string) =>
    send<{ username: string }>("POST", "/api/login", { username, password }),
  logout: () => send("POST", "/api/logout"),
  methods: () => getOptional<T.AuthMethods>("/api/auth/methods"),
  oidcStart: "/api/auth/oidc/start",
  oidcCallback: "/api/auth/oidc/callback",
};

export const account = {
  get: () => get<T.Account>("/api/account"),
  /** Closes every session, this one included. */
  changePassword: (current_password: string, new_password: string) =>
    send("POST", "/api/account/password", { current_password, new_password }),
  models: (all: boolean) => get<{ catalog: T.CatalogGroup[] }>(`/api/models${all ? "?all=1" : ""}`),
  link: (provider: T.ProviderId, body: Record<string, string>) => send("POST", `/api/account/${provider}/link`, body),
  unlink: (provider: T.ProviderId) => send("DELETE", `/api/account/${provider}/link`),
};

export const preferences = {
  get: () => get<T.Preferences>("/api/preferences"),
  set: (changes: Record<string, string | boolean>) => send<T.Preferences>("POST", "/api/preferences", changes),
};

export interface OutgoingMessage {
  content: string;
  anonymize: boolean;
  provider: T.ProviderId;
  model: string;
  source?: T.Source;
  connection_id?: number;
  /** Part of it was pasted: none of it is taken for what the person says. */
  pasted?: boolean;
}

export const conversations = {
  list: () => get<T.Conversation[]>("/api/conversations"),
  create: (title: string, project_id: number | null, memory = true) =>
    send<{ id: number; title: string }>("POST", "/api/conversations", {
      title,
      ...(project_id && { project_id }),
      ...(!memory && { memory }),
    }),
  update: (
    conversation: number,
    changes: { title?: string; favorite?: boolean; project_id?: number | null; shared?: boolean; memory?: boolean },
  ) => send("PATCH", `/api/conversations/${conversation}`, changes),
  /** `forget`: also the lines of the memory that come from it. */
  remove: (conversation: number, forget = false) =>
    send("DELETE", `/api/conversations/${conversation}${forget ? "?memory=true" : ""}`),
  messages: (conversation: number) => get<T.ApiMessage[]>(`/api/conversations/${conversation}/messages`),
  /** Conversation 0 means "not created yet", in `project` when there is one. */
  async preview(
    conversation: number,
    { project, memory }: { project: number | null; memory: boolean },
    content: string,
    signal?: AbortSignal,
  ): Promise<string> {
    const json = { content, ...(conversation === 0 && { ...(project && { project_id: project }), ...(!memory && { memory }) }) };
    const options = signal ? { json, signal } : { json };
    const response = await request(`/api/conversations/${conversation}/anonymize-preview`, options);
    const payload: unknown = await response.json();
    if (payload && typeof payload === "object" && "anonymized" in payload && typeof payload.anonymized === "string") {
      return payload.anonymized;
    }
    throw new ApiError("", response.status);
  },
  async *stream(conversation: number, message: OutgoingMessage): AsyncGenerator<T.StreamEvent> {
    const response = await request(`/api/conversations/${conversation}/messages/stream`, { json: message });
    if (!response.body) throw new ApiError("", 0);
    for await (const data of readEvents(response.body)) yield JSON.parse(data) as T.StreamEvent;
  },
  /** Where several people write: the reply comes to all of them through `follow`. */
  post: (conversation: number, message: OutgoingMessage) =>
    send<{ id: number; user_message_anonymized: string }>("POST", `/api/conversations/${conversation}/messages`, {
      ...message,
      wait: false,
    }),
  /** Everything that comes after the message `after`, for as long as the right to read lasts. */
  async *follow(conversation: number, after: number, signal: AbortSignal): AsyncGenerator<T.LiveEvent> {
    const response = await request(`/api/conversations/${conversation}/events?after=${after}`, { signal, live: true });
    if (!response.body) throw new ApiError("", 0);
    for await (const { name, data } of readFrames(response.body)) {
      yield (data === null ? { name: "ping", data } : { name, data: JSON.parse(data) as unknown }) as T.LiveEvent;
    }
  },
  stop: (conversation: number) => send("POST", `/api/conversations/${conversation}/stop`),
  read: (conversation: number, up_to: number) => send("POST", `/api/conversations/${conversation}/read`, { up_to }),
  typing: (conversation: number) => send("POST", `/api/conversations/${conversation}/typing`),
  tools: (conversation: number) => get<T.ToolChoice>(`/api/conversations/${conversation}/tools`),
  setTools: (conversation: number, choice: Partial<T.ToolChoice>) => send("PUT", `/api/conversations/${conversation}/tools`, choice),
  /** Says how a program goes. `page` names the window that has it. */
  report: async (conversation: number, step: number, page: string, report: T.PageReport) => {
    const path = `/api/conversations/${conversation}/calls/${step}`;
    const json = { page, ...report };
    await (report.state === "closed" ? sendLast(path, json) : request(path, { json }));
  },
};

/** Null on a server that does not say. */
export const features = () => getOptional<T.Features>("/api/features");

export const files = {
  /** The text of a file joined to a message, and what was not read in it. Nothing is kept. */
  extract: async (file: File) =>
    (await (await request("/api/files/extract", { form: fileForm(file) })).json()) as T.ExtractedFile,
};

export const shares = {
  create: (input: { content: string; title: string | null; expires_in_hours: number | null; export_allowed: boolean }) =>
    send<T.ShareCreated>("POST", "/api/mapping-share", input),
  /** Another text with the same tokens. */
  extend: (share_code: string, content: string) =>
    send<T.ShareCreated>("POST", "/api/mapping-share", { share_code, content }),
  maskFile: async (file: File, fields: Record<string, string>) =>
    (await (await request("/api/mapping-share/file", { form: fileForm(file, fields) })).json()) as T.MaskedFile,
  restoreFile: async (share_code: string, file: File) =>
    (await (await request("/api/mapping-share/restore-file", { form: fileForm(file, { share_code }) })).json()) as T.RestoredFile,
  list: () => get<T.Share[]>("/api/mapping-share"),
  restore: (share_code: string, text: string) =>
    send<{ text: string }>("POST", "/api/mapping-share/translate", { share_code, text }),
  revoke: (code: string) => send("POST", `/api/mapping-share/${id(code)}/revoke`),
  remove: (code: string) => send("DELETE", `/api/mapping-share/${id(code)}`),
  export: async (code: string) => (await request(`/api/mapping-share/${id(code)}/export`)).blob(),
};

export const terms = {
  list: () => get<T.Term[]>("/api/custom-terms"),
  add: (term: T.TermInput) => send<T.Term>("POST", "/api/custom-terms", term),
  remove: (term: number) => send("DELETE", `/api/custom-terms/${term}`),
  setLocked: (ids: number[], locked: boolean) => send("POST", "/api/custom-terms/bulk-lock", { ids, locked }),
  deploy: (term: number, scope: string) => send("POST", `/api/custom-terms/${term}/deploy`, { scope }),
  import: (list: T.TermInput[]) =>
    send<{ imported: number; skipped: number }>("POST", "/api/custom-terms/import", { terms: list }),
};

export const termLists = {
  get: () => get<T.TermLists>("/api/admin/term-lists"),
  preview: (list: T.TermListInput) => send<T.TermListPreview>("POST", "/api/admin/term-lists/preview", list),
  add: (list: T.TermListInput) => send<{ terms: number }>("POST", "/api/admin/term-lists", list),
  replace: (list: number, body: T.TermListInput) => send<{ terms: number }>("PUT", `/api/admin/term-lists/${list}`, body),
  remove: (list: number) => send("DELETE", `/api/admin/term-lists/${list}`),
  directory: (choice: { people: boolean; groups: boolean }) => send("PUT", "/api/admin/term-lists/directory", choice),
};

export const keys = {
  list: () => get<T.ApiKey[]>("/api/keys"),
  create: (input: { label: string; expires_in_days: number | null; kind: T.ApiKey["kind"] }) =>
    send<{ id: number; key: string; label: string }>("POST", "/api/keys", input),
  remove: (key: number) => send("DELETE", `/api/keys/${key}`),
};

export const extension = {
  meta: () => get<{ version: string; available: boolean; filename: string }>("/api/extension/meta"),
  download: "/api/extension/vsix",
};

export const admin = {
  users: () => get<T.User[]>("/api/admin/users"),
  createUser: (user: { username: string; password: string; role: T.Role }) => send("POST", "/api/admin/users", user),
  removeUser: (username: string) => send("DELETE", `/api/admin/users/${id(username)}`),
  samePeople: (users: { username: string; id: string }[]) => send("POST", "/api/admin/users/same-person", { users }),
  setRole: (username: string, role: T.Role) => send("PATCH", `/api/admin/users/${id(username)}/role`, { role }),
  backend: () => get<{ backend: "local" | "ldap" } & T.Lockable>("/api/admin/auth-backend"),
  setBackend: (backend: "local" | "ldap") => send("POST", "/api/admin/auth-backend", { backend }),
  ldap: () => get<T.LdapConfig>("/api/admin/ldap-config"),
  setLdap: (config: Record<string, string>) => send("POST", "/api/admin/ldap-config", config),
  testLdap: (config: Record<string, string>) => send<T.TestResult>("POST", "/api/admin/ldap-config/test", config),
  tenants: () => get<T.Tenant[]>("/api/admin/ldap-tenants"),
  addTenant: (tenant: T.TenantInput) =>
    send("POST", "/api/admin/ldap-tenants", tenant),
  updateTenant: (tenant: number, body: T.TenantInput) =>
    send("PATCH", `/api/admin/ldap-tenants/${tenant}`, body),
  removeTenant: (tenant: number) => send("DELETE", `/api/admin/ldap-tenants/${tenant}`),
  entities: () => get<T.EntitySettings>("/api/admin/entity-settings"),
  setEntities: (disabled: string[]) => send("POST", "/api/admin/entity-settings", { disabled }),
  audit: (limit: number) => get<T.AuditEvent[]>(`/api/admin/audit-log?limit=${limit}`),
  oidc: () => getOptional<T.OidcConfig>("/api/admin/oidc-config"),
  setOidc: (config: T.OidcConfig) => send("POST", "/api/admin/oidc-config", config),
  testOidc: (config: T.OidcConfig) => send<T.TestResult>("POST", "/api/admin/oidc-config/test", config),
  health: () => getOptional<T.HealthCheck[]>("/api/admin/health"),
};

export const contract = {
  list: () => getOptional<T.Connection[]>("/api/admin/connections"),
  create: (input: T.ConnectionInput) => send<T.Connection>("POST", "/api/admin/connections", input),
  update: (connection: number, input: Partial<T.ConnectionInput>) =>
    send<T.Connection>("PATCH", `/api/admin/connections/${connection}`, input),
  remove: (connection: number) => send("DELETE", `/api/admin/connections/${connection}`),
  test: (connection: number) => send<T.TestResult>("POST", `/api/admin/connections/${connection}/test`),
  makeDefault: (connection: number) => send("POST", `/api/admin/connections/${connection}/default`),
  policy: () => getOptional<T.ConnectionPolicy>("/api/admin/connection-policy"),
  setPolicy: (personal: T.PersonalRule[], stored: "keep" | "delete") =>
    send<T.ConnectionPolicy>("POST", "/api/admin/connection-policy", { personal, stored }),
  usage: (from: string, to: string, group: T.UsageGroup) =>
    getOptional<T.UsageRow[]>(`/api/admin/usage?from=${from}&to=${to}&group_by=${group}`),
  usageCsv: (from: string, to: string, group: T.UsageGroup) =>
    `/api/admin/usage.csv?from=${from}&to=${to}&group_by=${group}`,
};

export const gateway = {
  activity: () => getOptional<T.GatewayActivity[]>("/api/activity"),
  allActivity: () => getOptional<T.GatewayActivity[]>("/api/admin/activity"),
};

export const workstations = {
  files: () => get<T.ManagedFiles>("/api/admin/managed-settings"),
};

export const setup = {
  status: () => getOptional<T.SetupStatus>("/api/setup/status"),
  admin: (code: string, username: string, password: string) =>
    send("POST", "/api/setup/admin", { code, username, password }),
  /** Where the wizard opens again after an interruption. */
  move: (step: T.SetupStep) => send("POST", "/api/setup/step", { step }),
  complete: () => send("POST", "/api/setup/complete"),
};

export const toolsPolicy = {
  get: () => getOptional<T.ToolsPolicy>("/api/admin/tools"),
  set: (policy: Omit<T.ToolsPolicy, "code_ready">) => send<T.ToolsPolicy>("POST", "/api/admin/tools", policy),
  /** Searches one harmless word. */
  test: (address: string) => send<{ results: number }>("POST", "/api/admin/tools/test-search", { address }),
};

/** The accounts of this person at the services that the company opened. */
export const connectors = {
  list: async () => (await get<{ connectors: T.Connector[] }>("/api/connectors")).connectors,
  /** The address of the sign-in page of the service. */
  connect: (connector: number) => send<{ url: string }>("POST", `/api/connectors/${connector}/connect`),
  disconnect: (connector: number) => send("DELETE", `/api/connectors/${connector}/account`),
};

export const adminConnectors = {
  /** Null when this server has no connectors. */
  list: () => getOptional<{ connectors: T.AdminConnector[]; ready: T.ReadyConnector[] }>("/api/admin/connectors"),
  add: (connector: T.NewConnector) => send<T.AdminConnector>("POST", "/api/admin/connectors", connector),
  change: (connector: number, changes: Partial<Omit<T.NewConnector, "url" | "auth">> & { enabled?: boolean; real_values?: boolean }) =>
    send<T.AdminConnector>("PATCH", `/api/admin/connectors/${connector}`, changes),
  remove: (connector: number) => send("DELETE", `/api/admin/connectors/${connector}`),
  /** Reads the tools again, with the account of this administrator. */
  refresh: (connector: number) => send<T.AdminConnector>("POST", `/api/admin/connectors/${connector}/refresh`),
  review: (connector: number, tools: Pick<T.ConnectorTool, "name" | "digest" | "usable" | "reads">[]) =>
    send<T.AdminConnector>("PUT", `/api/admin/connectors/${connector}/tools`, { tools }),
};

/** The memory of this person. No route takes the name of somebody else. */
export const memory = {
  get: () => get<T.Memory>("/api/memory"),
  turn: (on: boolean) => send("PUT", "/api/memory", { on }),
  /** `closed`: only the lines of the projects that are closed to this person. */
  erase: (closed = false) => send<{ erased: number }>("DELETE", `/api/memory${closed ? "?closed=true" : ""}`),
  add: (text: string, project_id: number | null) => send<T.MemoryLine>("POST", "/api/memory/lines", { text, project_id }),
  change: (line: number, text: string) => send<T.MemoryLine>("PATCH", `/api/memory/lines/${line}`, { text }),
  remove: (line: number) => send("DELETE", `/api/memory/lines/${line}`),
  answer: (answer: { keep?: number[]; drop?: number[] }) => send("POST", "/api/memory/answer", answer),
  of: (conversation: number) => get<T.ChatMemory>(`/api/conversations/${conversation}/memory`),
  policy: () => getOptional<{ allowed: boolean }>("/api/admin/memory-policy"),
  setPolicy: (allowed: boolean) => send<{ allowed: boolean }>("POST", "/api/admin/memory-policy", { allowed }),
};

export const projects = {
  /** Null when this server has no projects. */
  list: () => getOptional<T.Project[]>("/api/projects"),
  create: (input: T.ProjectInput) => send<T.ProjectDetail>("POST", "/api/projects", input),
  get: (project: number) => get<T.ProjectDetail>(`/api/projects/${project}`),
  update: (project: number, changes: T.ProjectInput) =>
    send<T.ProjectDetail>("PATCH", `/api/projects/${project}`, changes),
  remove: (project: number) => send("DELETE", `/api/projects/${project}`),
  items: (project: number) => get<T.ProjectItem[]>(`/api/projects/${project}/items`),
  item: (project: number, item: number) => get<T.ProjectItem>(`/api/projects/${project}/items/${item}`),
  addText: (project: number, name: string, content: string) =>
    send<T.ProjectItem>("POST", `/api/projects/${project}/items`, { name, content }),
  addFile: async (project: number, file: File) =>
    (await (await request(`/api/projects/${project}/files`, { form: fileForm(file) })).json()) as T.ProjectItem,
  removeItem: (project: number, item: number) => send("DELETE", `/api/projects/${project}/items/${item}`),
  members: (project: number) => get<T.ProjectMembers>(`/api/projects/${project}/members`),
  setMembers: (project: number, members: T.ProjectMembers) =>
    send<T.ProjectMembers>("PUT", `/api/projects/${project}/members`, members),
  /** `lost_terms`: protected terms of the person leaving that no longer cover the project. */
  give: (project: number, username: string) =>
    send<{ lost_terms: number }>("PUT", `/api/projects/${project}/owner`, { username }),
  /** Gives up the access to the project of somebody else. */
  leave: (project: number) => send("POST", `/api/projects/${project}/leave`),
  chats: (project: number) => get<T.Conversation[]>(`/api/projects/${project}/chats`),
  /** Every project of the company, for an administrator. */
  all: () => get<T.Ownership[]>("/api/admin/projects"),
  /** The administrator gives the project of somebody else, and gets nothing in it. */
  reassign: (project: number, username: string) =>
    send<{ lost_terms: number }>("PUT", `/api/admin/projects/${project}/owner`, { username }),
  policy: () => getOptional<T.ProjectsPolicy>("/api/admin/projects-policy"),
  setPolicy: (changes: Partial<T.ProjectsPolicy>) =>
    send<T.ProjectsPolicy>("POST", "/api/admin/projects-policy", changes),
};
