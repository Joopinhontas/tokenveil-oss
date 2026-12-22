import { parseMasked, tokenType, type Part } from "./parse";

export type Segment = { kind: "text"; text: string } | { kind: "masked"; token: string; value: string | null };

/** What a value of a given type must look like. Used to settle ambiguous boundaries. */
const SHAPES: Record<string, RegExp> = {
  EMAIL_ADDRESS: /^\S+@\S+$/,
  IP_ADDRESS: /^[0-9a-fA-F:.]+(?:\/\d+)?$/,
  IP_INTERNAL: /^[0-9a-fA-F:.]+(?:\/\d+)?$/,
  MAC_ADDRESS: /^[0-9a-fA-F:-]+$/,
  PHONE_NUMBER: /^[+(]?\d[\d ().-]{5,}$/,
  IBAN_CODE: /^[A-Z]{2}\d{2}[A-Z0-9 ]+$/,
  CREDIT_CARD: /^\d[\d -]+$/,
  FR_NIR: /^\d[\dAB ]+$/,
  HOSTNAME: /^\S+$/,
  API_SECRET: /^\S+$/,
  PERSON: /^[^\d@]+$/,
};

const MAX_STEPS = 4000;

/**
 * Finds which real value stands behind each token by comparing the masked text
 * with the real one. The API returns the two texts but not the pairs yet.
 * Returns null when the texts do not line up.
 */
export function align(
  masked: string,
  real: string,
  known: ReadonlyMap<string, string> = new Map(),
): Segment[] | null {
  const pairs = new Map(known);
  const maskedLines = masked.split("\n");
  const realLines = real.split("\n");
  // The engine works line by line, so lines match unless a value spans several of them.
  if (maskedLines.length !== realLines.length) return alignChunk(masked, real, pairs);

  const segments: Segment[] = [];
  for (let i = 0; i < maskedLines.length; i++) {
    const line = alignChunk(maskedLines[i]!, realLines[i]!, pairs);
    if (!line) return alignChunk(masked, real, new Map(known));
    if (i > 0) pushText(segments, "\n");
    for (const segment of line) {
      if (segment.kind === "text") pushText(segments, segment.text);
      else segments.push(segment);
    }
  }
  return segments;
}

function pushText(segments: Segment[], text: string): void {
  const last = segments.at(-1);
  if (last?.kind === "text") last.text += text;
  else segments.push({ kind: "text", text });
}

function alignChunk(masked: string, real: string, pairs: Map<string, string>): Segment[] | null {
  const parts = parseMasked(masked, pairs);
  let steps = 0;
  const values: string[] = [];

  /** First with values that look like their type, then with anything that lines up. */
  let strict = true;

  function match(index: number, position: number): boolean {
    if (++steps > MAX_STEPS) return false;
    const part = parts[index];
    if (!part) return position === real.length;
    if (part.kind === "text") {
      return real.startsWith(part.text, position) && match(index + 1, position + part.text.length);
    }
    for (const end of candidateEnds(parts, index, position, real, pairs, strict)) {
      values[index] = real.slice(position, end);
      if (match(index + 1, end)) return true;
    }
    return false;
  }

  if (!match(0, 0)) {
    strict = false;
    steps = 0;
    if (!match(0, 0)) return null;
  }
  return parts.map((part, index) => {
    if (part.kind === "text") return { kind: "text", text: part.text };
    const value = values[index]!;
    // The back end leaves a token as is when it no longer has its value.
    if (value === part.raw) return { kind: "masked", token: part.token, value: null };
    if (!pairs.has(part.token)) pairs.set(part.token, value);
    return { kind: "masked", token: part.token, value };
  });
}

/** Possible ends for the value that starts at `position`, most likely first. */
function* candidateEnds(
  parts: Part[],
  index: number,
  position: number,
  real: string,
  pairs: ReadonlyMap<string, string>,
  strict: boolean,
): Generator<number> {
  const part = parts[index]!;
  if (part.kind !== "token") return;
  const expected = pairs.get(part.token);
  if (expected !== undefined) {
    const end = position + expected.length;
    if (real.slice(position, end).toLowerCase() === expected.toLowerCase()) yield end;
  }
  if (real.startsWith(part.raw, position)) yield position + part.raw.length;

  const shape = SHAPES[tokenType(part.token)];
  const fits = (end: number) => !shape || shape.test(real.slice(position, end));
  const next = parts[index + 1];
  if (!next) {
    if (position < real.length && (!strict || fits(real.length))) yield real.length;
    return;
  }
  if (next.kind === "token") {
    for (let end = position + 1; end < real.length; end++) if (!strict || fits(end)) yield end;
    return;
  }
  const unlikely: number[] = [];
  for (let end = real.indexOf(next.text, position + 1); end !== -1; end = real.indexOf(next.text, end + 1)) {
    if (fits(end)) yield end;
    else if (unlikely.length < 50) unlikely.push(end);
  }
  if (!strict) yield* unlikely;
}

export function pairsOf(segments: readonly Segment[]): Map<string, string> {
  const pairs = new Map<string, string>();
  for (const segment of segments) {
    if (segment.kind === "masked" && segment.value !== null && !pairs.has(segment.token)) {
      pairs.set(segment.token, segment.value);
    }
  }
  return pairs;
}

/**
 * Marks already known values in a text whose masked version has not arrived yet
 * (reply being streamed). Longest values first, whole words only.
 */
export function markKnown(real: string, pairs: ReadonlyMap<string, string>): Segment[] {
  const values = [...pairs].filter(([, value]) => value.length > 2).sort((a, b) => b[1].length - a[1].length);
  if (!values.length) return [{ kind: "text", text: real }];
  const tokenOf = new Map(values.map(([token, value]) => [value, token] as const));
  const alternatives = values.map(([, value]) => value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")).join("|");
  const pattern = new RegExp(`(?<![\\p{L}\\p{N}_])(?:${alternatives})(?![\\p{L}\\p{N}_])`, "gu");
  const segments: Segment[] = [];
  let cursor = 0;
  for (const found of real.matchAll(pattern)) {
    if (found.index > cursor) segments.push({ kind: "text", text: real.slice(cursor, found.index) });
    segments.push({ kind: "masked", token: tokenOf.get(found[0])!, value: found[0] });
    cursor = found.index + found[0].length;
  }
  if (cursor < real.length) segments.push({ kind: "text", text: real.slice(cursor) });
  return segments;
}
