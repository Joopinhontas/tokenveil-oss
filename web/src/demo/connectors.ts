import type { AdminConnector, Connector, ConnectorTool, NewConnector, PageReport, ToolChoice, ToolStep } from "../lib/api/types";
import type { Masker } from "./mask";

/** Two invented services, and what the simulated AI does with one that is on: it reads, then asks to write. */

const tool = (name: string, title: string, description: string, reads: boolean, fields: string[], reviewed = true): ConnectorTool => ({
  name, title, description, reads, usable: reviewed, current: reviewed, known: reviewed, claims_reading: reads, digest: name,
  input: { properties: Object.fromEntries(fields.map((field) => [field, { type: "string" }])) },
});

const state = {
  connectors: [
    {
      id: 1, name: "Suivi des demandes", url: "https://demandes.vauban.example/mcp", host: "demandes.vauban.example",
      auth: "oauth", enabled: true, real_values: false, private_hosts: [], key_set: false, client_id: "tokenveil", issuer: null, connected: true,
      tools: [
        tool("search_tickets", "Chercher une demande", "Find tickets by words.", true, ["query"]),
        tool("add_comment", "Ajouter un commentaire", "Add a comment to a ticket.", false, ["ticket", "comment"]),
      ],
    },
    {
      id: 2, name: "Wiki interne", url: "https://wiki.vauban.example/mcp", host: "wiki.vauban.example",
      auth: "oauth", enabled: true, real_values: false, private_hosts: ["wiki.vauban.example"], key_set: false, client_id: null, issuer: null, connected: false,
      tools: [
        tool("read_page", "Lire une page", "Read one page.", true, ["page"]),
        tool("delete_page", "Supprimer une page", "Delete one page for good.", false, ["page"], false),
      ],
    },
  ] as AdminConnector[],
  choices: {} as Record<string, ToolChoice>,
  nextId: 3,
  /** The sending that waits for a yes, by conversation. */
  waiting: {} as Record<string, (report: PageReport["state"]) => void>,
};

const READY = [{ name: "GitHub", url: "https://api.githubcopilot.com/mcp/", documentation: "https://docs.github.com/" }];
const find = (id: string) => state.connectors.find((one) => one.id === Number(id));
const open = () => state.connectors.some((one) => one.enabled);
const pause = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

const listed = (one: AdminConnector): Connector => ({
  id: one.id, name: one.name, host: one.host, auth: one.auth, open: one.enabled, real_values: one.real_values,
  connected: one.auth !== "oauth" || Boolean(one.connected), connected_at: null,
  tools: one.tools.filter((tool) => tool.current && tool.usable).map(({ title, reads }) => ({ title, reads })),
});

export const offeredTools = () => ({ web: false, code: false, python: null, connectors: open() });

type Handler = (body: never, id: string, query: URLSearchParams) => unknown;

export const connectorRoutes: [method: string, path: RegExp, handler: Handler][] = [
  ["GET", /^\/api\/connectors$/, () => ({ connectors: state.connectors.filter((one) => one.enabled).map(listed) })],
  ["POST", /^\/api\/connectors\/(\d+)\/connect$/, (_body, id) => {
    const one = find(id);
    if (one) one.connected = true;
    return { url: `${location.origin}${location.pathname}#/${location.hash.includes("admin") ? "admin" : "settings"}/connectors/connected` };
  }],
  ["DELETE", /^\/api\/connectors\/(\d+)\/account$/, (_body, id) => {
    const one = find(id);
    if (one) one.connected = false;
    return { ok: true };
  }],
  ["GET", /^\/api\/conversations\/(\d+)\/tools$/, (_body, id) => state.choices[id] ?? { web: false, code: false, trusted: false, connectors: [] }],
  ["PUT", /^\/api\/conversations\/(\d+)\/tools$/, (changes: Partial<ToolChoice>, id) =>
    (state.choices[id] = { web: false, code: false, trusted: false, connectors: [], ...state.choices[id], ...changes })],
  ["POST", /^\/api\/conversations\/(\d+)\/calls\/\d+$/, (report: PageReport, id) => {
    if (report.state !== "waiting") state.waiting[id]?.(report.state);
    return { ok: true };
  }],
  ["GET", /^\/api\/admin\/connectors$/, () => ({ connectors: state.connectors, ready: READY })],
  ["POST", /^\/api\/admin\/connectors$/, ({ key, client, ...given }: NewConnector) => {
    const host = URL.canParse(given.url) ? new URL(given.url).hostname : "";
    const added: AdminConnector = {
      ...given, host, id: state.nextId++, enabled: false, real_values: false, key_set: Boolean(key), client_id: client?.client_id ?? null, issuer: null, connected: false, tools: [],
    };
    state.connectors = [...state.connectors, added];
    return added;
  }],
  ["PATCH", /^\/api\/admin\/connectors\/(\d+)$/, (changes: Partial<AdminConnector>, id) => Object.assign(find(id)!, changes)],
  ["DELETE", /^\/api\/admin\/connectors\/(\d+)$/, (_body, id) => {
    state.connectors = state.connectors.filter((one) => one.id !== Number(id));
    return { ok: true };
  }],
  ["POST", /^\/api\/admin\/connectors\/(\d+)\/refresh$/, (_body, id) => {
    const one = find(id)!;
    if (!one.tools.length) one.tools = [tool("read", "Lire", "Read something.", true, ["query"], false)];
    return one;
  }],
  ["PUT", /^\/api\/admin\/connectors\/(\d+)\/tools$/, ({ tools }: { tools: Pick<ConnectorTool, "name" | "usable" | "reads">[] }, id) => {
    const one = find(id)!;
    one.tools = one.tools.map((tool) => {
      const review = tools.find((other) => other.name === tool.name);
      return review ? { ...tool, usable: review.usable, reads: review.reads, current: true, known: true } : tool;
    });
    return one;
  }],
];

/** The calls of one reply, told as they go. Nothing when no connector is on. */
export async function calls(conversation: string, content: string, own: Masker, nextId: () => number, tell: (steps: ToolStep[]) => void): Promise<ToolStep[]> {
  const on = state.connectors.find((one) => one.enabled && one.connected && state.choices[conversation]?.connectors.includes(one.id));
  const tools = on?.tools.filter((one) => one.current && one.usable) ?? [];
  const steps: ToolStep[] = [];
  const put = (step: ToolStep) => {
    steps.splice(steps.findIndex((one) => one.id === step.id) >>> 0, 1, step);
    tell([...steps]);
  };
  for (const tool of tools.slice(0, 2)) {
    const words = content.slice(0, 80);
    const input = JSON.stringify(Object.fromEntries(Object.keys(tool.input.properties ?? {}).map((field) => [field, field === "ticket" ? "VPN-214" : words])));
    const masked = own.mask(input);
    const output = tool.reads ? "VPN-214 : « Plus d'accès depuis lundi », ouverte par Nadia Benali." : "Commentaire ajouté à VPN-214.";
    const step: ToolStep = {
      id: nextId(), tool: tool.name, by_provider: false, status: "running", error: null, input, input_anonymized: masked, output: "", output_anonymized: "", sources: [], files: [],
      via: { connector: on!.id, name: on!.name, host: on!.host, tool: tool.name, title: tool.title, reads: tool.reads, real_values: on!.real_values },
      leaves: on!.real_values ? input : masked,
    };
    if (!tool.reads) {
      const answer = new Promise<PageReport["state"]>((resolve) => (state.waiting[conversation] = resolve));
      put({ ...step, status: "waiting" });
      const said = await answer;
      delete state.waiting[conversation];
      if (said !== "allowed") {
        put({ ...step, status: "failed", error: said === "refused" ? "refused" : "closed" });
        continue;
      }
    }
    put(step);
    await pause(700);
    put({ ...step, status: "done", output, output_anonymized: own.mask(output) });
  }
  return steps;
}
