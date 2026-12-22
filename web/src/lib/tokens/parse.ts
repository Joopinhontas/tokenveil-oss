/** Exact shape of an intact token: <PERSON_1>, <AMOUNT_THOUSANDS_2>. Same rule as the back end. */
const TOKEN = /<([A-Z][A-Z0-9_]*)_(\d+)>/g;

/** A token the model altered: changed case, escaped brackets, spaces, lost underscore. */
const ALTERED = /\\?(?:&lt;|<)\s*([A-Za-z][A-Za-z0-9 _\\-]{2,40}?)\s*\\?(?:&gt;|>)/g;

export type Part = { kind: "text"; text: string } | { kind: "token"; token: string; raw: string };

export function tokenType(token: string): string {
  return token.slice(1, token.lastIndexOf("_"));
}

function normalise(inner: string): string | null {
  const cleaned = inner.replace(/[\\ ]/g, "").replace(/-/g, "_").toUpperCase();
  const match = /^([A-Z][A-Z_]*?)_?(\d+)$/.exec(cleaned);
  return match ? `<${match[1]!.replace(/_+$/, "")}_${match[2]}>` : null;
}

/**
 * Splits a masked text into literal text and tokens. Altered tokens are only
 * recognised when `known` contains them: `<div>` stays text.
 */
export function parseMasked(masked: string, known?: ReadonlyMap<string, string>): Part[] {
  const found: { start: number; end: number; token: string }[] = [];
  for (const match of masked.matchAll(TOKEN)) {
    found.push({ start: match.index, end: match.index + match[0].length, token: match[0] });
  }
  if (known?.size) {
    const upper = new Map([...known.keys()].map((token) => [token.toUpperCase(), token]));
    for (const match of masked.matchAll(ALTERED)) {
      const start = match.index;
      const end = start + match[0].length;
      if (found.some((other) => start < other.end && end > other.start)) continue;
      const candidate = normalise(match[1]!);
      const token = candidate && upper.get(candidate);
      if (token) found.push({ start, end, token });
    }
    found.sort((a, b) => a.start - b.start);
  }

  const parts: Part[] = [];
  let cursor = 0;
  for (const { start, end, token } of found) {
    if (start > cursor) parts.push({ kind: "text", text: masked.slice(cursor, start) });
    parts.push({ kind: "token", token, raw: masked.slice(start, end) });
    cursor = end;
  }
  if (cursor < masked.length) parts.push({ kind: "text", text: masked.slice(cursor) });
  return parts;
}

export function countTokens(masked: string): number {
  return masked.match(TOKEN)?.length ?? 0;
}

/**
 * While a reply streams, the end of the text can be half a token ("<EMAIL_ADD").
 * The server cannot restore it yet, so it must not be displayed yet either.
 */
export function holdBackPartialToken(text: string): string {
  return text.replace(/(?:<|&lt;)(?:[A-Z][A-Z0-9_]{0,43})?$|&(?:l|lt)?$/, "");
}
