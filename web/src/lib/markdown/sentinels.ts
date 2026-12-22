import type { Segment } from "../tokens/align";

/**
 * Masked values travel through the Markdown parser as private-use characters:
 * no Markdown syntax in a value can act on the page, and no parser can cut one.
 * U+E000 starts, U+E010 to U+E019 are the digits of the index, U+E001 ends.
 */
const START = "\uE000";
const END = "\uE001";
export const SENTINEL = /\uE000([\uE010-\uE019]+)\uE001/g;

export type Masked = Extract<Segment, { kind: "masked" }>;

/** Keeps the same number for the same value, so that finished blocks stay identical while a reply grows. */
export class Registry {
  readonly items: Masked[] = [];
  readonly #index = new Map<string, number>();

  mark(segment: Masked): string {
    const key = `${segment.token}\n${segment.value ?? ""}`;
    let index = this.#index.get(key);
    if (index === undefined) {
      index = this.items.push(segment) - 1;
      this.#index.set(key, index);
    }
    const digits = [...String(index)].map((digit) => String.fromCharCode(0xe010 + Number(digit))).join("");
    return START + digits + END;
  }

  resolve(digits: string): Masked | undefined {
    return this.items[Number([...digits].map((char) => char.charCodeAt(0) - 0xe010).join(""))];
  }
}

export function toSource(segments: readonly Segment[], registry: Registry): string {
  return segments
    .map((segment) =>
      segment.kind === "masked" ? registry.mark(segment) : segment.text.replace(/[\uE000-\uE019]/g, ""),
    )
    .join("");
}
