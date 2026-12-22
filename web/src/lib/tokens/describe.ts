import { parseMasked, tokenType } from "./parse";

/** How many times each type appears, in order of appearance. */
export function countByType(masked: string): Record<string, number> {
  const counts: Record<string, number> = {};
  for (const part of parseMasked(masked)) {
    if (part.kind !== "token") continue;
    const type = tokenType(part.token);
    counts[type] = (counts[type] ?? 0) + 1;
  }
  return counts;
}

const MAX_TITLE = 64;

/**
 * Conversation title without any real value, because the server stores titles in
 * clear. Prefers the first sentence that has no token at all ("Par où commencer ?"),
 * otherwise leaves an ellipsis in place of the values.
 */
export function safeTitle(masked: string, fallback: string): string {
  const sentences = masked
    .replace(/```[\s\S]*?(?:```|$)/g, "\n")
    .split(/\n|(?<=[.!?:])\s+/)
    .map((sentence) => sentence.replace(/\s+/g, " ").trim())
    .filter(Boolean);
  const hasToken = (text: string) => parseMasked(text).some((part) => part.kind === "token");
  const plain = sentences.find((sentence) => sentence.split(" ").length > 2 && !hasToken(sentence));
  const title = plain ?? withoutValues(sentences.find((sentence) => /\p{L}{3}/u.test(withoutValues(sentence))) ?? "");
  if (!title) return fallback;
  if (title.length <= MAX_TITLE) return title.replace(/[\s,;:]+$/, "");
  const cut = title.slice(0, MAX_TITLE);
  return `${cut.slice(0, Math.max(cut.lastIndexOf(" "), 40)).replace(/[\s,.;:(…]+$/, "")}…`;
}

function withoutValues(sentence: string): string {
  const text = parseMasked(sentence)
    .map((part) => (part.kind === "text" ? part.text : "…"))
    .join("");
  return text
    .replace(/ ?\([^()]*…[^()]*\)/g, "")
    .replace(/…(?:[ ,]*…)+/g, "…")
    .replace(/^[\s…,;:.]+/, "")
    .replace(/…\./g, "…")
    .trim();
}
