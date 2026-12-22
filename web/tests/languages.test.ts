import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { parse, type AST } from "svelte/compiler";
import { afterEach, describe, expect, it } from "vitest";
import { i18n } from "../src/lib/i18n/index.svelte";
import { browserLang, LANGUAGES, type Lang } from "../src/lib/i18n/languages";
import { formatNumber } from "../src/lib/util/time";

const SOURCE = join(import.meta.dirname, "../src");

afterEach(() => i18n.use("fr"));

describe("the first language", () => {
  it.each([
    [["en-US", "fr"], "en"],
    [["fr-CA"], "fr"],
    [["ja", "fr-FR", "en"], "fr"],
    [["ja"], "en"],
    [[], "en"],
  ])("is the first known one of the browser: %j gives %s", (wanted, expected) => {
    expect(browserLang(wanted)).toBe(expected);
  });

  it("gives way to the choice of the person, and ignores an unknown one", async () => {
    await i18n.follow("fr");
    expect([i18n.lang, document.documentElement.lang]).toEqual(["fr", "fr"]);
    await i18n.follow("en");
    expect([i18n.lang, i18n.t.common.save, document.documentElement.lang]).toEqual(["en", "Save", "en"]);
    await i18n.follow("xx");
    expect(i18n.lang).toBe(browserLang());
  });
});

/** Every path of a dictionary, with the kind of what is there. */
function shape(value: unknown, path = ""): string[] {
  if (typeof value !== "object" || value === null) return [`${path}: ${typeof value}`];
  return Object.entries(value).flatMap(([key, inner]) => shape(inner, `${path}.${key}`));
}

describe.each(Object.keys(LANGUAGES) as Lang[])("the language %s", (lang) => {
  it("has the same sentences as the master, error codes included", async () => {
    expect(shape(await LANGUAGES[lang].load()).sort()).toEqual(shape(await LANGUAGES.fr.load()).sort());
  });
  it("writes numbers its own way", async () => {
    await i18n.use(lang);
    expect(formatNumber(1234567)).toBe(new Intl.NumberFormat(LANGUAGES[lang].locale).format(1234567));
  });
});

describe("French", () => {
  it("never leaves a sign or a guillemet alone at the start or at the end of a line", () => {
    const source = readFileSync(join(SOURCE, "lib/i18n/fr.ts"), "utf8");
    // A plain space lets the line break there: U+00A0 does not.
    const loose = source.split("\n").filter((line) => /« | »|\p{L} [?!](?=["`])|\p{L} [:;] \p{L}/u.test(line));
    // Except where the person writes: the example becomes their message.
    expect(loose.filter((line) => !line.includes("Par où commencer"))).toEqual([]);
  });
});

describe("components", () => {
  /** Names, keys, commands and what is the same in every language. */
  const SAME_EVERYWHERE = /^(TokenVeil|Claude Code|Entra ID|Esc|(Alt\+|Ctrl )\p{Lu}|docker .*|CN=.*|[A-Z]{2,5}|.)$/u;
  const SPOKEN = new Set(["alt", "aria-description", "aria-label", "aria-roledescription", "help", "label", "placeholder", "title"]);
  const words = (text: string) => /\p{L}/u.test(text) && !SAME_EVERYWHERE.test(text.trim());

  function sentences(node: unknown, found: string[]): void {
    if (Array.isArray(node)) return node.forEach((inner) => sentences(inner, found));
    if (typeof node !== "object" || node === null) return;
    const typed = node as AST.SvelteNode;
    if (typed.type === "Attribute") {
      const parts = Array.isArray(typed.value) ? typed.value : [];
      const texts = parts.flatMap((part) => (part.type === "Text" ? [part.data] : []));
      if (SPOKEN.has(typed.name)) found.push(...texts.filter(words));
      return sentences(parts.length ? parts.filter((part) => part.type !== "Text") : typed.value, found);
    }
    if (typed.type === "Text" && words(typed.data)) found.push(typed.data.trim());
    // A sentence put in a variable: two words, or an accent.
    else if ((typed as { type: string }).type === "Literal") {
      const text = (node as { value: unknown }).value;
      if (typeof text === "string" && /^\p{Lu}\p{L}*[ ,.]|[À-ÿ]/u.test(text) && words(text)) found.push(text);
    }
    for (const [key, inner] of Object.entries(node)) if (key !== "css" && key !== "comments") sentences(inner, found);
  }

  const everything = readdirSync(SOURCE, { recursive: true, encoding: "utf8" });
  const files = everything.filter((name) => name.endsWith(".svelte"));
  const scripts = everything.filter((name) => name.endsWith(".ts") && !/^(demo|lib[/]i18n)[/]/.test(name));

  it.each(files)("%s holds no sentence", (name) => {
    const found: string[] = [];
    sentences(parse(readFileSync(join(SOURCE, name), "utf8"), { modern: true }), found);
    expect(found).toEqual([]);
  });

  it.each(scripts)("%s holds no sentence", (name) => {
    const code = readFileSync(join(SOURCE, name), "utf8").replace(/^\s*(\/\/|\/?\*).*$/gm, "");
    const found = [...code.matchAll(/"((?:[^"\\\n]|\\.)*)"/g)].map((match) => match[1]!);
    expect(found.filter((text) => /^\p{Lu}\p{L}* \p{Ll}|[À-ÿ]/u.test(text) && words(text))).toEqual([]);
  });

  it("would be caught if they did", () => {
    const found: string[] = [];
    const bad = `<script>const a = "Rien n'est parti.";</script><p>Hello there</p><input placeholder="Your name" class="input wide" />`;
    sentences(parse(bad, { modern: true }), found);
    expect(found.sort()).toEqual(["Hello there", "Rien n'est parti.", "Your name"]);
  });
});
