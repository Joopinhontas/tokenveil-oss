import type {
  ProjectDetail,
  ProjectItem,
  ProjectMembers,
  AuditEvent,
  CatalogGroup,
  Connection,
  GatewayActivity,
  HealthCheck,
  LdapConfig,
  OidcConfig,
  TermLists,
  PersonalRule,
  UsageGroup,
  UsageRow,
  User,
  ManagedFile,
  ManagedFiles,
} from "../lib/api/types";

/* Invented people, companies and numbers. */
const now = Math.floor(Date.now() / 1000);
const HOUR = 3600;
const DAY = 24 * HOUR;

export const connections = (): Connection[] => [
  {
    id: 1,
    provider: "anthropic",
    name: "Claude, contrat groupe",
    hint: "x7Qa",
    is_default: true,
    models: [],
    groups: [],
    state: "ok",
    detail: "",
    checked_at: now - 2 * HOUR,
  },
  {
    id: 2,
    provider: "azure",
    name: "Azure OpenAI, Europe",
    hint: "41f0",
    is_default: false,
    models: ["gpt-5.2", "gpt-5.2-mini"],
    groups: ["Développement", "Support"],
    state: "ok",
    detail: "",
    checked_at: now - 2 * HOUR,
  },
  {
    id: 3,
    provider: "mistral",
    name: "Mistral, équipe juridique",
    hint: "9kTz",
    is_default: false,
    models: ["mistral-large"],
    groups: ["Juridique"],
    state: "revoked",
    detail: "401",
    checked_at: now - HOUR,
  },
];

export const personalRules = (): PersonalRule[] => [
  { provider: "claude", enabled: true, groups: ["Développement"], stored: 6 },
  { provider: "openai", enabled: false, groups: [], stored: 0 },
];

export const catalog: CatalogGroup[] = [
  {
    provider: "claude",
    provider_label: "Claude",
    source: "company",
    connection_id: 1,
    connection: "Claude, contrat groupe",
    models: [
      { id: "opus", label: "Claude Opus", source: "company" },
      { id: "sonnet", label: "Claude Sonnet", source: "company" },
    ],
  },
  {
    provider: "azure",
    provider_label: "Azure OpenAI",
    source: "company",
    connection_id: 2,
    connection: "Azure OpenAI, Europe",
    models: [
      { id: "gpt", label: "GPT", source: "company" },
      { id: "gpt-mini", label: "GPT mini", source: "company" },
    ],
  },
  {
    provider: "claude",
    provider_label: "Claude",
    source: "personal",
    connection_id: null,
    connection: null,
    models: [
      { id: "opus", label: "Claude Opus", source: "personal" },
      { id: "sonnet", label: "Claude Sonnet", source: "personal" },
    ],
  },
];

const row = (key: string, requests: number, input: number, output: number, source: UsageRow["source"] = "company") => ({
  key,
  label: key,
  source,
  requests,
  input_tokens: input,
  output_tokens: output,
});

export const usage: Record<UsageGroup, UsageRow[]> = {
  user: [
    row("hugo.lefevre", 1284, 9_412_000, 2_106_000),
    row("nadia.benali", 642, 4_180_500, 1_322_400),
    row("claire.morel", 518, 2_904_100, 880_300),
    row("hugo.lefevre", 96, 1_240_000, 310_000, "personal"),
    row("etienne.garnier", 204, 812_700, 402_900),
    row("sophie.lambert", 37, 96_400, 41_200),
  ],
  model: [
    row("Claude Sonnet", 1620, 11_020_000, 2_790_000),
    row("Claude Opus", 474, 4_980_000, 1_364_000),
    row("GPT", 591, 2_310_700, 806_800),
    row("GPT mini", 96, 335_000, 102_000),
  ],
  connection: [
    row("Claude, contrat groupe", 1998, 14_760_000, 3_844_000),
    row("Azure OpenAI, Europe", 687, 2_645_700, 908_800),
    row("Claude", 96, 1_240_000, 310_000, "personal"),
  ],
};

export const activity: GatewayActivity[] = [
  ["hugo.lefevre", "claude-code", "Claude Opus", { PERSON: 2, HOSTNAME: 4, IP_INTERNAL: 3 }, null],
  ["camille.roux", "claude-code", "Claude Sonnet", { EMAIL_ADDRESS: 1, API_SECRET: 1 }, null],
  ["hugo.lefevre", "claude-code", "Claude Opus", { HOSTNAME: 12 }, null],
  ["sophie.lambert", "codex", "GPT", {}, "Contenu illisible : une pièce jointe n'a pas pu être analysée."],
  ["sophie.lambert", "codex", "GPT", { PERSON: 1, CUSTOMER_REF: 2 }, null],
  ["camille.roux", "codex", "GPT mini", {}, null],
].map(([user, client, model, counts, reason], index) => ({
  unix_ms: (now - index * 1750 - 340) * 1000,
  user: user as string,
  client: client as string,
  provider: client === "codex" ? "azure" : "anthropic",
  model: model as string,
  session_id: `s${index}`,
  counts: counts as Record<string, number>,
  outcome: reason ? { status: "blocked", reason: reason as string } : { status: "sent" },
}));

export const users: User[] = [
  { username: "camille.roux", created_at: now - 90 * DAY, role: "admin" },
  { username: "claire.morel", created_at: now - 60 * DAY, role: "user" },
  { username: "hugo.lefevre", created_at: now - 41 * DAY, role: "user" },
  { username: "nadia.benali", created_at: now - 12 * DAY, role: "user" },
  { username: "paul.garnier", created_at: now - 80 * DAY, role: "user", closed: "disabled" },
];

export const termLists: TermLists = {
  lists: [
    { id: 1, name: "Clients", kind: "import", terms: 1284, updated_by: "camille.roux", updated_at: now - 3 * DAY },
    { id: 2, name: "", kind: "directory", terms: 412, updated_by: "", updated_at: now - HOUR },
  ],
  directory: { available: true, people: true, groups: false, failure: null },
};

export const audit: AuditEvent[] = [
  { id: 2, username: "claire.morel", conversation_id: 1, created_at: now - HOUR, entity_counts: { PERSON: 1, IP_INTERNAL: 2 }, total_replaced: 3 },
  { id: 1, username: "hugo.lefevre", conversation_id: 2, created_at: now - DAY, entity_counts: { IBAN_CODE: 1 }, total_replaced: 1 },
];

export const ldap: LdapConfig = {
  LDAP_SERVER: "",
  LDAP_BASE_DN: "",
  LDAP_SEARCH_FILTER: "",
  LDAP_BIND_DN: "",
  LDAP_BIND_PASSWORD: "",
  LDAP_USE_SSL: "true",
  LDAP_ALLOW_PLAIN: "false",
  LDAP_USER_DN_TEMPLATE: "",
  LDAP_REQUIRE_GROUP_DN: "",
  LDAP_CHECK_MINUTES: "5",
  LDAP_MAX_SILENCE_HOURS: "4",
};

export const oidc: OidcConfig = {
  enabled: true,
  name: "Entra ID",
  issuer: "https://login.microsoftonline.com/entreprise.example/v2.0",
  client_id: "tokenveil-production",
  client_secret: "••••••••",
  admin_group: "",
  user_group: "",
  create_accounts: true,
  session_hours: 12,
  key_days: 7,
  logout_uri: "https://tokenveil.entreprise.example/api/auth/oidc/logout",
  locked: ["issuer", "client_id"],
};

export const health = (provider: string): HealthCheck[] => [
  { id: "provider", state: "ok", code: "ok", detail: provider },
  { id: "detection", state: "ok", code: "ok", detail: "" },
  { id: "https", state: "warning", code: "https_off", detail: "La page est servie en HTTP." },
  { id: "backup", state: "warning", code: "backup_missing", detail: "Aucune sauvegarde pour l'instant." },
];

export const entities = [
  "PERSON", "ORGANIZATION", "LOCATION", "EMAIL_ADDRESS", "PHONE_NUMBER", "IP_ADDRESS", "IP_INTERNAL",
  "HOSTNAME", "IBAN_CODE", "CREDIT_CARD", "API_SECRET", "CUSTOM_TERM",
];

const ago = (hours: number) => Date.now() / 1000 - hours * 3600;

export const projects = (): ProjectDetail[] => [
  {
    id: 1,
    name: "Renouvellement du VPN",
    description: "Comparer les offres et préparer la bascule des agences.",
    instructions: "Réponds en français, en points courts. Le public est l'équipe réseau.",
    owner: "camille.roux",
    starred: true,
    archived: false,
    role: "owner",
    shared: true,
    items: 2,
    tokens: 17_000,
    knowledge_tokens: 50_000,
    created_at: ago(90),
    updated_at: ago(2),
  },
  {
    id: 2,
    name: "Contrats fournisseurs 2027",
    description: "Relecture des clauses avant signature.",
    instructions: "",
    owner: "hugo.lefevre",
    starred: false,
    archived: false,
    role: "use",
    shared: true,
    items: 1,
    tokens: 90_000,
    knowledge_tokens: 50_000,
    created_at: ago(200),
    updated_at: ago(30),
  },
  {
    id: 3,
    name: "Salon de printemps",
    description: "Le stand, les invitations, le planning.",
    instructions: "",
    owner: "nadia.benali",
    starred: true,
    archived: false,
    role: "use",
    shared: true,
    items: 0,
    tokens: 0,
    knowledge_tokens: 50_000,
    created_at: ago(400),
    updated_at: ago(60),
  },
];

const OFFER =
  "Ateliers Vauban propose un VPN pour douze agences.\nContact : Claire Morel, claire.morel@vauban.example, 06 39 98 12 45.\nPrix annuel : 18 400 euros.";

export const projectItems = (): Record<string, ProjectItem[]> => ({
  1: [
    { id: 11, kind: "file", name: "Offre Ateliers Vauban.docx", size: 31_000, tokens: 10_500, created_by: "camille.roux", created_at: ago(80), content: OFFER },
    { id: 12, kind: "text", name: "Inventaire des agences", size: 19_000, tokens: 6_500, created_by: "hugo.lefevre", created_at: ago(40), content: "Lyon : 24 postes\nGrenoble : 11 postes\nAnnecy : 8 postes" },
  ],
  2: [
    { id: 21, kind: "file", name: "Contrat cadre.docx", size: 270_000, tokens: 90_000, created_by: "hugo.lefevre", created_at: ago(190), content: "Article 1. Objet du contrat." },
  ],
});

export const projectMembers = (): Record<string, ProjectMembers> => ({
  1: {
    everyone: null,
    members: [
      { username: "hugo.lefevre", role: "edit" },
      { username: "nadia.benali", role: "use" },
    ],
  },
  2: { everyone: "use", members: [] },
  3: { everyone: null, members: [{ username: "camille.roux", role: "use" }] },
});

/** The last one is in a project that was closed to this person. */
export const projectChats = [
  { id: 901, title: "Comparer les trois offres", created_at: ago(3), favorite: 0, project_id: 1 },
  { id: 902, title: "Plan de bascule par agence", created_at: ago(26), favorite: 0, project_id: 1 },
  { id: 903, title: "Clauses de sortie", created_at: ago(50), favorite: 0, project_id: 9 },
];

const GATEWAY = "https://tokenveil.example.com/gateway";
const managed = (system: ManagedFile["system"], client: ManagedFile["client"], path: string): ManagedFile => ({
  system,
  client,
  path,
  content:
    client === "codex"
      ? `model_provider = "tokenveil"\n\n[model_providers.tokenveil]\nbase_url = "${GATEWAY}/openai/v1"\n`
      : `${JSON.stringify({ allowedProviders: ["customEndpoint"], env: { ANTHROPIC_BASE_URL: `${GATEWAY}/anthropic` } }, null, 2)}\n`,
});

/** Shortened: the server writes every setting. */
export const managedFiles: ManagedFiles = {
  gateway: GATEWAY,
  files: [
    managed("linux", "claude-code", "/etc/claude-code/managed-settings.json"),
    managed("linux", "codex", "/etc/codex/managed_config.toml"),
    managed("macos", "claude-code", "/Library/Application Support/ClaudeCode/managed-settings.json"),
    managed("macos", "codex", "/etc/codex/managed_config.toml"),
    managed("windows", "claude-code", "C:\\Program Files\\ClaudeCode\\managed-settings.json"),
    managed("windows", "codex", "%USERPROFILE%\\.codex\\managed_config.toml"),
  ],
};
