import { readdirSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { LANGUAGES, type Lang } from "../src/lib/i18n/languages";

/**
 * What a sentence is made of, whatever the language: its variables, its
 * tokens and the values it was given. A function is called with stand-ins
 * that are at once a word, a number above one and a list of three words.
 */
function stand(index: number): unknown {
  const items = ["a", "b", "c"].map((letter) => `ZQ${index}${letter}`);
  return Object.assign(items, { [Symbol.toPrimitive]: (hint: string) => (hint === "number" ? 7 : `ZQ${index}`) });
}

function render(value: unknown): string[] {
  if (typeof value === "string") return [value];
  if (typeof value === "function") {
    const out: unknown = value(...Array.from({ length: value.length }, (_, index) => stand(index)));
    return Array.isArray(out) ? out.map(String) : [String(out)];
  }
  return [];
}

/** Every sentence of a dictionary by its path, functions already called. */
function sentences(value: unknown, path = ""): Map<string, string[]> {
  const found = new Map<string, string[]>();
  if (typeof value === "object" && value !== null) {
    for (const [key, inner] of Object.entries(value)) for (const entry of sentences(inner, `${path}.${key}`)) found.set(...entry);
  } else found.set(path, render(value));
  return found;
}

const parts = (texts: string[], pattern: RegExp) => texts.flatMap((text) => text.match(pattern) ?? []).sort();
const VARIABLE = /\{[a-z_]+\}/g;
const GIVEN = /ZQ\d[a-c]?/g;
const TOKEN = /<[A-Z][A-Z0-9_]*_\d+>/g;
const QUOTES = /[«»„“”‚‘‹›]/gu;

const master = sentences(await LANGUAGES.fr.load());

describe.each(Object.keys(LANGUAGES) as Lang[])("every sentence in %s", (lang) => {
  const own = async () => sentences(await LANGUAGES[lang].load());

  it("is written, and keeps the variables, the tokens and the values of the French one", async () => {
    const wrong: string[] = [];
    for (const [path, texts] of await own()) {
      const french = master.get(path) ?? [];
      if (texts.some((text) => !text.trim())) wrong.push(`${path}: empty`);
      for (const [what, pattern] of [["variables", VARIABLE], ["values", GIVEN], ["tokens", TOKEN]] as const) {
        const mine = parts(texts, pattern);
        const theirs = parts(french, pattern);
        if (mine.join() !== theirs.join()) wrong.push(`${path}: ${what} ${mine.join(" ")} instead of ${theirs.join(" ")}`);
      }
    }
    expect(wrong).toEqual([]);
  });

  it("has no dash and only the quotation marks of the language", async () => {
    const allowed = new Set(LANGUAGES[lang].quotes);
    const wrong = [...(await own())].filter(([, texts]) =>
      texts.some((text) => /[\u2013\u2014]/u.test(text) || parts([text], QUOTES).some((mark) => !allowed.has(mark))),
    );
    expect(wrong.map(([path]) => path)).toEqual([]);
  });

  it.skipIf(lang === "fr")("puts no space before a sign, as French does", async () => {
    const wrong = [...(await own())].filter(([, texts]) => texts.some((text) => /[\p{L}\d)»“”][\u00a0\u202f ][?!:;]/u.test(text)));
    expect(wrong.map(([path]) => path)).toEqual([]);
  });
});

it("every dictionary beside fr.ts is a language of the list", () => {
  const files = readdirSync(join(import.meta.dirname, "../src/lib/i18n")).filter((name) => /^[a-z]{2}\.ts$/.test(name));
  expect(files.map((name) => name.slice(0, 2)).sort()).toEqual(Object.keys(LANGUAGES).sort());
});
