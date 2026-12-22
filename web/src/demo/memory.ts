import type { ChatMemory, Conversation, Heard, Memory, MemoryLine } from "../lib/api/types";

/** The memory of the demonstration. The real one only takes what its owner wrote, and masks it: docs/memory.md. */

const DAY = 86_400;
const ago = (days: number) => Date.now() / 1000 - days * DAY;
const line = (id: number, project_id: number | null, text: string, days: number, proposed = false, conversation_id: number | null = null) => ({
  id, project_id, text, proposed, conversation_id, created_at: ago(days), updated_at: ago(days),
});

const state = {
  allowed: true,
  on: true,
  nextId: 9000,
  lines: [
    line(1, null, "Je préfère les réponses courtes, avec les étapes numérotées.", 21),
    line(2, null, "Je travaille le matin, pas de réunion après 15 h.", 12),
    line(3, 1, "La bascule du VPN est prévue le 12 janvier.", 6, false, 901),
    line(4, 1, "Claire Morel décide du budget, Hugo Lefèvre s'occupe des agences.", 3, false, 902),
    line(5, 1, "L'agence de Grenoble passe en premier.", 0, true, 902),
    line(6, 1, "On garde l'ancien VPN pendant deux semaines.", 0, true, 902),
  ],
};
type Kept = (typeof state.lines)[number];

const LIMITS = { lines: 50, characters: 300 };
const shown = ({ proposed: _, ...rest }: Kept): MemoryLine => rest;
const at = (project: number | null, proposed: boolean) =>
  state.lines.filter((one) => one.project_id === project && one.proposed === proposed).map(shown);
const refuse = (status: number, code: string) =>
  new Response(JSON.stringify({ code }), { status, headers: { "content-type": "application/json" } });

function book(projects: readonly { id: number; name: string }[]): Memory {
  const places = [...new Set(state.lines.map((one) => one.project_id))].filter((id) => id === null || projects.some((one) => one.id === id));
  return {
    allowed: state.allowed,
    on: state.on,
    places: places.map((id) => ({
      project_id: id,
      project: projects.find((one) => one.id === id)?.name ?? null,
      lines: at(id, false),
      proposed: at(id, true),
    })),
    closed: 0,
    limits: LIMITS,
  };
}

const working = (chat: Conversation | undefined) => state.allowed && state.on && chat && !chat.without_memory && !chat.shared;

/** Number of lines that go with a message. */
export const sent = (chat: Conversation | undefined) => (working(chat) ? at(chat!.project_id ?? null, false).length : 0);

/** "Retiens que..." */
export function heard(chat: Conversation | undefined, content: string): Heard | null {
  const text = /(?:^|[.!?]\s+)(?:retiens|retenez|souviens-toi|souvenez-vous|n'oublie pas|n'oubliez pas|remember|merken sie sich,?|recuerde|ricordi|onthoud|lembre-se de) (?:que |qu'|that |dass |che |dat )([^\n]+?)[.!?]?$/im.exec(content)?.[1];
  if (!text || !working(chat)) return null;
  if (/mot de passe|password|clé api/i.test(text)) return { proposed: [], refused: "memory_secret" };
  if (state.lines.some((one) => one.text === capital(text))) return { proposed: [], refused: "memory_known" };
  const added = line(state.nextId++, chat!.project_id ?? null, capital(text), 0, true, chat!.id);
  state.lines.push(added);
  return { proposed: [shown(added)], refused: null };
}
const capital = (text: string) => text.charAt(0).toUpperCase() + text.slice(1);

export function forget(conversation: number, keptToo: boolean): void {
  state.lines = state.lines.filter((one) => one.conversation_id !== conversation || (!one.proposed && !keptToo));
  for (const one of state.lines) if (one.conversation_id === conversation) one.conversation_id = null;
}

function check(text: string): Response | null {
  if (/mot de passe|password|clé api/i.test(text)) return refuse(400, "memory_secret");
  return text.length > LIMITS.characters ? refuse(400, "memory_too_long") : null;
}

type Handler = (body: never, id: string, query: URLSearchParams) => unknown;

export const memoryRoutes = (
  projects: () => readonly { id: number; name: string }[],
  chat: (id: string) => Conversation | undefined,
): [method: string, path: RegExp, handler: Handler][] => [
  ["GET", /^\/api\/memory$/, () => book(projects())],
  ["PUT", /^\/api\/memory$/, ({ on }: { on: boolean }) => ({ ok: true, on: (state.on = on) })],
  ["DELETE", /^\/api\/memory$/, () => ({ erased: state.lines.splice(0).length })],
  ["POST", /^\/api\/memory\/lines$/, ({ text, project_id }: { text: string; project_id: number | null }) => {
    const refused = check(text);
    if (refused) return refused;
    const added = line(state.nextId++, project_id, text, 0);
    state.lines.push(added);
    return shown(added);
  }],
  ["PATCH", /^\/api\/memory\/lines\/(\d+)$/, ({ text }: { text: string }, id) => {
    const one = state.lines.find((other) => other.id === Number(id));
    const refused = check(text);
    if (refused || !one) return refused ?? refuse(404, "not_found");
    Object.assign(one, { text, updated_at: Date.now() / 1000 });
    return shown(one);
  }],
  ["DELETE", /^\/api\/memory\/lines\/(\d+)$/, (_body, id) => {
    state.lines = state.lines.filter((one) => one.id !== Number(id));
    return { ok: true };
  }],
  ["POST", /^\/api\/memory\/answer$/, ({ keep = [], drop = [] }: { keep?: number[]; drop?: number[] }) => {
    state.lines = state.lines.filter((one) => !drop.includes(one.id));
    for (const one of state.lines) if (keep.includes(one.id)) one.proposed = false;
    return { ok: true };
  }],
  ["GET", /^\/api\/conversations\/(\d+)\/memory$/, (_body, id): ChatMemory => {
    const found = chat(id);
    const place = found?.project_id ?? null;
    return {
      used: working(found) ? at(place, false).length : null,
      without: found?.without_memory ?? false,
      proposed: working(found) ? at(place, true) : [],
      kept: state.lines.filter((one) => one.conversation_id === Number(id) && !one.proposed).length,
    };
  }],
  ["GET", /^\/api\/admin\/memory-policy$/, () => ({ allowed: state.allowed })],
  ["POST", /^\/api\/admin\/memory-policy$/, ({ allowed }: { allowed: boolean }) => ({ allowed: (state.allowed = allowed) })],
];

export const remembers = () => state.allowed;
