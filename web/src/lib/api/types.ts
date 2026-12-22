/** Payloads of the HTTP API. */

export type ProviderId =
  | "claude"
  | "gemini"
  | "openai"
  | "mistral"
  | "vertex"
  | "bedrock"
  | "azure"
  | "demo";

export type Role = "admin" | "user";

export interface Account {
  username: string;
  role: Role;
  /** Where the password is checked. Only a local one changes here. */
  source?: "local" | "ldap" | "oidc";
  linked: boolean;
  claude_link_method: "oauth_token" | "api_key" | null;
  gemini_linked: boolean;
  vertex_linked: boolean;
  bedrock_linked: boolean;
  openai_linked: boolean;
  mistral_linked: boolean;
  azure_linked: boolean;
  /** providers a person may connect. Absent means all of them. */
  personal_allowed?: ProviderId[];
  /** accounts the administrator switched off after they were connected. */
  personal_disabled?: ProviderId[];
  groups?: string[];
}

/** Every value is a string, booleans included ("true", "false"). */
export interface Preferences {
  display_name?: string;
  avatar_color?: string;
  avatar_emoji?: string;
  theme?: string;
  auto_preview?: string;
  compact_mode?: string;
  anonymize_default?: string;
  language?: string;
}

export interface Conversation {
  id: number;
  title: string;
  created_at: number;
  favorite: number;
  /** Null outside any project. */
  project_id?: number | null;
  author?: string;
  /** Open to the members of its project. */
  shared?: boolean;
  /** Something was written since this person last read it. */
  unread?: boolean;
  /** Its author opened it without their memory. */
  without_memory?: boolean;
}

/** What somebody may do in a conversation that is open before them. */
export interface ThreadHead {
  title: string;
  author: string;
  project_id: number | null;
  shared: boolean;
  /** Several people wrote in it, or may. */
  joint: boolean;
  /** May rename, close, delete, and stop any reply. */
  keeper: boolean;
}

export interface ApiMessage {
  id?: number;
  /** Who asked, for a message as for its reply. */
  author?: string;
  /** The token that stood for the author, when the AI has to know who speaks. */
  author_anonymized?: string | null;
  /** The reply was cut before its end. */
  truncated?: boolean;
  /** The model refused the tools, or only those of the connectors. */
  without_tools?: boolean;
  without_connectors?: boolean;
  /** Lines of the memory that the AI received, for the one who asked only. */
  memory?: number;
  role: "user" | "assistant";
  content: string;
  anonymized_content: string;
  created_at: number;
  provider: ProviderId | null;
  model: string | null;
  knowledge?: KnowledgeUsed | null;
  /** Sent unmasked, by choice. */
  clear?: boolean;
  /** What was asked of the tools. On the question, when no reply came. */
  steps?: ToolStep[];
}

/** One call of a tool. The `_anonymized` texts are the ones the AI wrote and read. */
export interface ToolStep {
  id: number;
  tool: string;
  /** The provider of the AI did it on its side. */
  by_provider: boolean;
  status: "waiting" | "running" | "done" | "failed";
  /** Why it failed, as a stable name. */
  error: string | null;
  input: string;
  input_anonymized: string;
  output: string;
  output_anonymized: string;
  sources: { title: string; url: string }[];
  files: { name: string; size: number }[];
  /** The program ran without asking, because the person said so for this conversation. */
  trusted?: boolean;
  /** The connector that was called. */
  via?: ConnectorCall | null;
  /** The very text that leaves for a search or a connector. */
  leaves?: string | null;
}

export interface ConnectorCall {
  connector: number;
  name: string;
  host: string;
  tool: string;
  title: string;
  /** The administrator says that it only reads. */
  reads: boolean;
  /** It receives real values in place of tokens. */
  real_values: boolean;
}

/** What one person turned on in one conversation. */
export interface ToolChoice {
  web: boolean;
  code: boolean;
  /** Programs start without asking each time. */
  trusted: boolean;
  /** The connectors that are on. */
  connectors: number[];
}

export type ConnectorAuth = "oauth" | "key" | "none";

/** A connector as everybody sees it. */
export interface Connector {
  id: number;
  name: string;
  host: string;
  auth: ConnectorAuth;
  /** False when an administrator closed it since this person connected. */
  open: boolean;
  real_values: boolean;
  connected: boolean;
  connected_at: number | null;
  tools: { title: string; reads: boolean }[];
}

/** A tool as its server describes it. All of it is written by strangers. */
export interface ConnectorTool {
  name: string;
  title: string;
  description: string;
  input: { properties?: Record<string, unknown> };
  claims_reading: boolean | null;
  /** Says which description was on the screen. */
  digest: string;
  /** This very description was reviewed. */
  current: boolean;
  /** Another one was. */
  known: boolean;
  usable: boolean;
  reads: boolean;
}

/** A connector as an administrator sees it. */
export interface AdminConnector {
  id: number;
  name: string;
  url: string;
  host: string;
  auth: ConnectorAuth;
  enabled: boolean;
  real_values: boolean;
  private_hosts: string[];
  key_set: boolean;
  client_id: string | null;
  issuer: string | null;
  tools: ConnectorTool[];
  /** With the account of this administrator. */
  connected?: boolean;
}

export interface NewConnector {
  name: string;
  url: string;
  auth: ConnectorAuth;
  private_hosts: string[];
  key?: string;
  client?: { client_id: string; client_secret: string };
}

export interface ReadyConnector {
  name: string;
  /** `{host}` stands for the host of the company. */
  url: string;
  documentation: string;
}

export interface PythonFiles {
  version: string;
  files: string[];
}

export interface OfferedTools {
  web: boolean;
  code: boolean;
  python: PythonFiles | null;
  /** A connector is open. */
  connectors?: boolean;
}

export interface MadeFile {
  name: string;
  bytes: ArrayBuffer;
}

/** What a page says about the program it was asked to run, or the sending it was asked to allow. */
export type PageReport =
  | { state: "waiting" | "running" | "refused" | "stopped" | "closed" | "allowed" }
  | { state: "done"; output: string; error: string | null; files: { name: string; size: number }[] }
  | { state: "failed"; reason: "timeout" | "memory" | "load" };

/** What the company opens. */
export interface ToolsPolicy {
  web: boolean;
  web_address: string | null;
  /** The contracts of the company include the search of the provider. */
  web_provider: boolean;
  code: boolean;
  /** False when Python is not installed beside the server. */
  code_ready: boolean;
}

/** Whose contract pays and answers: the company's, or the person's own account. */
export type Source = "company" | "personal";

/** One group per account: with two contracts of the same provider, it appears twice. */
export interface CatalogGroup {
  provider: ProviderId;
  provider_label: string;
  source?: Source;
  connection_id?: number | null;
  /** Name of the contract. */
  connection?: string | null;
  /** Why the list could not be read from the provider. */
  problem?: string | null;
  problem_code?: string | null;
    models: { id: string; label: string; source?: Source; /** What it can use here. */ tools?: boolean; web?: boolean }[];
}

export type StreamEvent =
  | { text: string; steps?: ToolStep[]; done?: undefined; error?: undefined }
  | {
      done: true;
      text: string;
      text_anonymized: string;
      user_message_anonymized: string | null;
      knowledge?: KnowledgeUsed | null;
      truncated?: boolean;
      steps?: ToolStep[];
      /** The model refused the tools and answered without them. */
      without_tools?: boolean;
      without_connectors?: boolean;
      memory?: number;
      /** "Remember that..." was understood in the question. */
      remember?: Heard | null;
      error?: undefined;
    }
  | { error: string; done?: undefined; code?: string; /** What was received before the failure. */ text?: string };

/** What happens in a conversation, as the server tells it. `ping` only says that the line is alive. */
export type LiveEvent =
  | { name: "conversation"; data: ThreadHead }
  | { name: "message"; data: ApiMessage }
  | { name: "ready" | "ping"; data: unknown }
  | { name: "writing"; data: { asker: string; question: number; text: string; steps?: ToolStep[] } | { more: string; steps?: ToolStep[] } | null }
  | { name: "failed"; data: { error: string; code?: string } }
  | { name: "typing"; data: string[] };

export interface ShareCreated {
  share_code: string;
  anonymized: string;
  title: string | null;
  expires_at: number | null;
  export_allowed: boolean;
}

export interface Share {
  share_code: string;
  title: string | null;
  /** Names of the files masked with it. Empty once it ended. */
  files: string[];
  anonymized_preview: string;
  created_at: number;
  expires_at: number | null;
  uses: number;
  last_used_at: number | null;
  export_allowed: boolean;
  status: "active" | "expired" | "revoked";
}

/** A file masked for an AI in another tab. The server does not keep it. */
export interface MaskedFile {
  share_code: string;
  /** What the copy says. */
  anonymized: string;
  /** The beginning only. */
  cut: boolean;
  detected: Record<string, number>;
  /** Base64. Null for what cannot be written again, such as a PDF: its text remains. */
  file: string | null;
  mime?: string;
  removed: string[];
  notes: ReadingNote[];
}

export interface RestoredFile {
  file: string;
  mime: string;
  name: string;
  removed: string[];
  /** How many values came back. */
  restored: number;
  /** Values whose token is not in the file any more. */
  missing: { token: string; value: string }[];
  /** Tokens that this mapping does not know. */
  unknown: string[];
}

/** What could not be read in a file. */
export interface ReadingNote {
  note: string;
  pages?: number[];
}

/** A file read for a message. */
export interface ExtractedFile {
  text: string;
  notes: ReadingNote[];
}

export interface Term {
  id: number;
  term: string;
  is_regex: number | boolean;
  label: string;
  created_by: string | null;
  created_at: number;
  locked: number | boolean;
  scope_username: string | null;
}

export interface TermInput {
  term: string;
  is_regex: boolean;
  label: string;
  locked?: boolean;
  scope_username?: string | null;
}

/** Terms that protect everybody, stored and replaced as a whole. Their content never comes back. */
export interface TermListInfo {
  id: number;
  name: string;
  kind: "import" | "directory";
  terms: number;
  updated_by: string;
  updated_at: number;
}

export interface TermLists {
  lists: TermListInfo[];
  directory: {
    /** False without a read account. */
    available: boolean;
    people: boolean;
    groups: boolean;
    /** Why the names could not be read again. */
    failure: string | null;
  };
}

export interface TermListInput {
  name: string;
  text: string;
  category: string;
  /** Dangerous terms that are wanted all the same. */
  keep: string[];
}

export interface TermListPreview {
  terms: number;
  categories: Record<string, number>;
  duplicates: number;
  short_forms: number;
  set_aside: { term: string; reason: string }[];
  /** `set_aside` only holds the first ones. */
  set_aside_count: number;
  ignored_columns: number;
  examples: string[];
}

export interface ApiKey {
  id: number;
  label: string;
  prefix: string;
  created_at: number;
  last_used_at: number | null;
  expires_at: number | null;
  revoked: number;
  calls_today: number;
  calls_day: string | null;
  kind: "api" | "extension";
}

export interface User {
  username: string;
  created_at: number;
  role: Role;
  /** Why the directory or the SSO no longer vouches for them. */
  closed?: "gone" | "disabled" | "not_in_group" | null;
  /** The directory gives another identifier to this name: only an administrator can tell whether it is the same person. */
  new_identifier?: { id: string; closed_before: boolean } | null;
}

export type Renewed = User & { new_identifier: NonNullable<User["new_identifier"]> };

export type LdapField =
  | "LDAP_SERVER"
  | "LDAP_BASE_DN"
  | "LDAP_SEARCH_FILTER"
  | "LDAP_BIND_DN"
  | "LDAP_BIND_PASSWORD"
  | "LDAP_USE_SSL"
  | "LDAP_ALLOW_PLAIN"
  | "LDAP_USER_DN_TEMPLATE"
  | "LDAP_REQUIRE_GROUP_DN"
  | "LDAP_CHECK_MINUTES"
  | "LDAP_MAX_SILENCE_HOURS";

/** Names of the fields set by the environment: shown, never editable. */
export interface Lockable {
  locked?: string[];
}

type RecentLdapField = "LDAP_ALLOW_PLAIN" | "LDAP_CHECK_MINUTES" | "LDAP_MAX_SILENCE_HOURS";
export type LdapConfig = Record<Exclude<LdapField, RecentLdapField>, string | null> & {
  [field in RecentLdapField]?: string | null;
} & Lockable;

export interface Tenant {
  id: number;
  name: string;
  group_dn: string;
  /** null when the directory cannot be reached. */
  current_count: number | null;
}

export interface TenantInput {
  name: string;
  group_dn: string;
}

export interface TestResult {
  ok: boolean;
  error?: string;
  code?: string;
}

export interface EntitySettings {
  available: string[];
  disabled: string[];
}

export interface AuditEvent {
  id: number;
  username: string;
  conversation_id: number | null;
  created_at: number;
  entity_counts: Record<string, number>;
  total_replaced: number;
}

export interface AuthMethods {
  password: boolean;
  oidc: { name: string } | null;
}

export interface OidcConfig extends Lockable {
  enabled: boolean;
  name: string;
  issuer: string;
  client_id: string;
  /** Masked on read. Sending the mask back keeps the stored secret. */
  client_secret: string;
  admin_group: string;
  /** Empty: everybody the provider accepts. */
  user_group?: string;
  groups_claim?: string;
  scopes?: string;
  /** False: only people who already have an account. */
  create_accounts?: boolean;
  /** How long a session lasts after a sign-in. */
  session_hours?: number;
  /** How long API keys work after the last sign-in. */
  key_days?: number;
  /** Read only, to declare at the provider. */
  redirect_uri?: string;
  logout_uri?: string;
}

export interface GatewayActivity {
  unix_ms: number;
  user: string;
  client: string;
  provider: string;
  model: string;
  session_id: string;
  counts: Record<string, number>;
  outcome: { status: "sent" } | { status: "blocked"; reason: string };
}

export type SetupStep = "admin" | "provider" | "signin" | "tools" | "check";

/** What this server offers. */
export interface Features {
  /** Files joined to a message. */
  chat_files?: boolean;
  /** Files in a project. */
  project_files: boolean;
  /** Files masked for an AI in another tab. */
  share_files?: boolean;
  /** What a person may turn on in a conversation. */
  tools?: OfferedTools;
  /** Anybody may turn their memory on. */
  memory?: boolean;
}

export interface SetupStatus {
  needed: boolean;
  step: SetupStep | null;
}

export interface HealthCheck {
  id: string;
  state: "ok" | "warning" | "error";
  /** Stable name of the situation. `detail` says the same in English, for a log. */
  code?: string;
  /** Names of connections, or a number of days. */
  about?: string[];
  detail: string;
}

/* Company contract: ORG-PROVIDERS.md. */

export interface Access {
  /** Empty means everyone. */
  groups: string[];
}

export interface Connection extends Access {
  id: number;
  provider: string;
  name: string;
  /** Last characters only, the credential itself is never returned. */
  hint: string;
  is_default: boolean;
  /** Empty means every model of the contract. */
  models: string[];
  state: "ok" | "exhausted" | "revoked" | "unreachable";
  detail: string;
  checked_at: number | null;
  /** Set by the configuration of the server: shown, not editable. */
  locked?: boolean;
  /** Only after new credentials: what the provider answered to them. They are kept anyway. */
  test?: TestResult;
}

export interface ConnectionInput extends Access {
  provider: string;
  name: string;
  models: string[];
  /** Left out when an existing connection keeps its credential. */
  credentials?: Record<string, string>;
}

export interface PersonalRule extends Access {
  provider: string;
  enabled: boolean;
  /** Accounts already connected by employees, counted by the server. */
  stored?: number;
}

export interface ConnectionPolicy extends Lockable {
  personal: PersonalRule[];
}

export type UsageGroup = "user" | "model" | "connection";

export interface UsageRow {
  key: string;
  label: string;
  source: Source;
  provider?: string;
  requests: number;
  input_tokens: number;
  output_tokens: number;
}

/* Memory: docs/memory.md. */

/** One thing that the person chose to have remembered, or may choose. */
export interface MemoryLine {
  id: number;
  project_id: number | null;
  /** Where it comes from. Null once this conversation is deleted, or when it was typed here. */
  conversation_id: number | null;
  created_at: number;
  updated_at: number;
  text: string;
}

export interface MemoryPlace {
  project_id: number | null;
  project: string | null;
  lines: MemoryLine[];
  proposed: MemoryLine[];
}

export interface Memory {
  /** By the administrator. */
  allowed: boolean;
  /** By this person. */
  on: boolean;
  places: MemoryPlace[];
  /** Lines of projects that are closed to this person. */
  closed: number;
  limits: { lines: number; characters: number };
}

/** The memory in one conversation. */
export interface ChatMemory {
  /** Lines that go with the messages. Null where the memory is not used. */
  used: number | null;
  without: boolean;
  proposed: MemoryLine[];
  /** Lines that come from it. */
  kept: number;
}

export interface Heard {
  proposed: MemoryLine[];
  /** Why nothing is proposed, as a stable name. */
  refused: string | null;
}

/* Projects: docs/projects.md. */

export type ProjectRight = "use" | "edit";

export interface Project {
  id: number;
  name: string;
  description: string;
  owner: string;
  /** What the person reading this may do. */
  role: "owner" | ProjectRight;
  shared: boolean;
  starred: boolean;
  archived: boolean;
  /** Number of documents, and their size all together. */
  items: number;
  tokens: number;
  created_at: number;
  updated_at: number;
}

export interface ProjectDetail extends Project {
  /** Added to every chat of the project, masked like the rest. */
  instructions: string;
  /** Size up to which the documents are sent whole. */
  knowledge_tokens: number;
}

export type ProjectInput = Partial<
  Pick<ProjectDetail, "name" | "description" | "instructions" | "starred" | "archived">
>;

export interface ProjectItem {
  id: number;
  kind: "text" | "file";
  name: string;
  size: number;
  tokens: number;
  created_by: string;
  created_at: number;
  /** What could not be read in a file. Only given when it is added. */
  notes?: ReadingNote[];
  /** Only given for one item. */
  content?: string;
}

export interface ProjectMembers {
  /** Null: only the people below. */
  everyone: ProjectRight | null;
  members: { username: string; role: ProjectRight }[];
}

/** What an administrator sees of a project: never its name nor what it holds. */
export interface Ownership {
  id: number;
  owner: string;
  shared: boolean;
  members: number;
  items: number;
  created_at: number;
  updated_at: number;
}

export interface ProjectsPolicy {
  sharing: boolean;
  knowledge_tokens: number;
}

/** What an answer could read in the documents of its project. */
export interface KnowledgeUsed {
  mode: "whole" | "extracts";
  /** `name` is null once the document is deleted, or the project closed. */
  items: { id: number; name: string | null; extracts: number }[];
}

/** Settings ready to install on a workstation. */
export interface ManagedFile {
  system: "windows" | "macos" | "linux";
  client: "claude-code" | "codex";
  path: string;
  content: string;
}

export interface ManagedFiles {
  /** Null when this page was not reached over HTTPS. */
  gateway: string | null;
  files: ManagedFile[];
}
