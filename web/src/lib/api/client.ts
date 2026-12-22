export class ApiError extends Error {
  constructor(
    message: string,
    /** HTTP status, or 0 when the server could not be reached. */
    readonly status: number,
    readonly retryAfter: number | null = null,
    /** Stable name of the problem, when the server gives one. */
    readonly code: string | null = null,
    /** The document of a project that caused it: its number, or "instructions". */
    readonly item: number | "instructions" | null = null,
    /** The line of the memory that caused it. */
    readonly line: number | null = null,
    /** Where a file holds what could not be masked. */
    readonly place: string | null = null,
  ) {
    super(message);
    this.name = "ApiError";
  }
}

export interface RequestOptions {
  method?: string;
  json?: unknown;
  form?: FormData;
  signal?: AbortSignal;
  /** Leaves even if the page closes right after. */
  keepalive?: boolean;
  /** For an answer that never ends: otherwise Firefox holds the same request of a second tab until the first is over. */
  live?: boolean;
}

type Transport = (path: string, init: RequestInit) => Promise<Response>;

let onUnauthorized = () => {};
const direct: Transport = (path, init) => fetch(path, init);
let transport = direct;

export function setUnauthorizedHandler(handler: () => void): void {
  onUnauthorized = handler;
}

/** Used by the labelled demonstration, which must not reach the server, and by tests. */
export function setTransport(replacement: Transport): void {
  transport = replacement;
}

export async function request(path: string, { method, json, form, signal, keepalive, live }: RequestOptions = {}): Promise<Response> {
  const body = form ?? (json === undefined ? undefined : JSON.stringify(json));
  const init: RequestInit = { method: method ?? (body === undefined ? "GET" : "POST"), credentials: "same-origin" };
  if (body !== undefined) init.body = body;
  if (json !== undefined) init.headers = { "content-type": "application/json" };
  if (signal) init.signal = signal;
  if (keepalive) init.keepalive = true;
  if (live) init.cache = "no-store";

  let response: Response;
  try {
    response = await transport(path, init);
  } catch (cause) {
    if (signal?.aborted) throw cause;
    throw new ApiError("", 0);
  }
  if (response.ok) return response;
  if (response.status === 401 && path !== "/api/login") onUnauthorized();
  const { detail, code, item, line, place } = await errorBody(response);
  throw new ApiError(detail, response.status, Number(response.headers.get("retry-after")) || null, code, item, line, place);
}

let closing = false;
if (typeof window !== "undefined") {
  window.addEventListener("pagehide", () => (closing = true), { capture: true });
  window.addEventListener("pageshow", () => (closing = false), { capture: true });
}

/**
 * Says something that must arrive even if the page is closing. Firefox then drops a beacon and a `keepalive`
 * request: only one that waits for its answer gets through. The others forbid that one, and keep `keepalive`.
 */
export async function sendLast(path: string, json: unknown): Promise<void> {
  if (closing && transport === direct) {
    try {
      const last = new XMLHttpRequest();
      last.open("POST", path, false);
      last.setRequestHeader("content-type", "application/json");
      last.send(JSON.stringify(json));
      return;
    } catch {
      // Forbidden here: the request below is the one that works.
    }
  }
  await request(path, { json, keepalive: true });
}

type Problem = Pick<ApiError, "code" | "item" | "line" | "place"> & { detail: string };

async function errorBody(response: Response): Promise<Problem> {
  const payload = (await response.json().catch(() => null)) as Record<string, unknown> | null;
  const item = payload?.item;
  return {
    detail: typeof payload?.detail === "string" ? payload.detail : "",
    code: typeof payload?.code === "string" ? payload.code : null,
    item: typeof item === "number" || item === "instructions" ? item : null,
    line: typeof payload?.memory_line === "number" ? payload.memory_line : null,
    place: typeof payload?.place === "string" ? payload.place : null,
  };
}

export async function get<T>(path: string): Promise<T> {
  return (await request(path)).json() as Promise<T>;
}

export async function send<T = unknown>(method: "POST" | "PUT" | "PATCH" | "DELETE", path: string, json?: unknown): Promise<T> {
  const response = await request(path, { method, json });
  return (response.status === 204 ? undefined : await response.json()) as T;
}

/** For routes that a server may not have: null means "this server does not offer it". */
export async function getOptional<T>(path: string): Promise<T | null> {
  try {
    return await get<T>(path);
  } catch (error) {
    if (error instanceof ApiError && (error.status === 404 || error.status === 405)) return null;
    throw error;
  }
}

/** The fields go first: the server reads them before it takes the file. */
export function fileForm(file: File, fields: Record<string, string> = {}): FormData {
  const form = new FormData();
  for (const [name, value] of Object.entries(fields)) form.append(name, value);
  form.append("file", file);
  return form;
}
