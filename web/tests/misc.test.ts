import { describe, expect, it } from "vitest";
import { splitAttachments, withAttachments } from "../src/lib/tokens/attachments";
import { toCsv } from "../src/lib/util/csv";
import { generatePassword } from "../src/lib/util/browser";
import { decodeText, toLines } from "../src/lib/util/text";
import { plainName } from "../src/lib/tools/python";
import { readCandidates } from "../src/pages/terms/candidates";
import { en } from "../src/lib/i18n/en";
import { fr } from "../src/lib/i18n/fr";

it("separates the files from what was typed", () => {
  const sent = withAttachments("Résume ce document", [{ ext: "pdf", text: "Contenu" }, { ext: "txt", text: "Suite" }]);
  const parts = splitAttachments([{ kind: "text", text: sent }]);
  expect(parts.map((part) => part.file)).toEqual([null, "PDF", "TXT"]);
});

describe("readCandidates", () => {
  it("reads the file of the scan script", () => {
    const file = { candidates: [{ term: "srv-web-02", source: "/etc/hosts", default_label: "HOSTNAME", suggested: false }, { term: " " }] };
    expect(readCandidates(JSON.stringify(file))).toEqual([{ term: "srv-web-02", label: "HOSTNAME", source: "/etc/hosts", suggested: false }]);
  });
  it("reads a plain list, without doubles", () => {
    expect(readCandidates('["Phoenix","Phoenix"]')).toHaveLength(1);
  });
  it.each(["{", "{}", "[]", "null", "[null, 3]"])("refuses %s", (json) => expect(readCandidates(json)).toBeNull());
});

it("never writes a formula in a CSV file", () => {
  expect(toCsv([["=1+1", "a,b", 'dit "oui"', 3]])).toBe(`'=1+1,"a,b","dit ""oui""",3`);
});

it("reads one value per line", () => expect(toLines(" a \n\nb\na")).toEqual(["a", "b"]));

it("reads the files that spreadsheets write", () => {
  const text = "Zyntéa;société\n";
  expect(decodeText(new TextEncoder().encode(text))).toBe(text);
  const single = Uint8Array.from(text, (character) => character.charCodeAt(0));
  expect(decodeText(single)).toBe(text);
  const double = new Uint8Array([0xff, 0xfe, ...[...text].flatMap((character) => [character.charCodeAt(0), 0])]);
  expect(decodeText(double)).toBe(text);
  // A workbook is an archive, not a text.
  expect(decodeText(new Uint8Array([0x50, 0x4b, 3, 4, 0, 0]))).toBeNull();
});

it("generates a password without ambiguous characters", () => {
  expect(generatePassword()).toMatch(/^[a-km-zA-HJ-NP-Z2-9]{16}$/);
  expect(generatePassword()).not.toBe(generatePassword());
});

describe("dictionaries", () => {
  function leaves(value: unknown, path = ""): [string, string][] {
    if (typeof value === "string") return [[path, value]];
    if (typeof value === "function") return [[path, [0, 1, 2].map((n) => String((value as (...a: unknown[]) => string)(n, n))).join(" ")]];
    return Object.entries(value as object).flatMap(([key, child]) => leaves(child, `${path}.${key}`));
  }
  it("have the same keys", () => {
    expect(leaves(en).map(([path]) => path).sort()).toEqual(leaves(fr).map(([path]) => path).sort());
  });
  it("have no long dash and no empty text", () => {
    for (const [path, value] of [...leaves(fr), ...leaves(en)]) {
      expect(value, path).not.toMatch(/[\u2013\u2014]/);
      expect(value.trim(), path).not.toBe("");
    }
  });
});

it("shows the name of a file made by a program as it is", () => {
  // A mark of direction turns "fdp.exe" into "exe.pdf" on the screen.
  expect(plainName("invoice\u202Efdp.exe")).toBe("invoicefdp.exe");
  expect(plainName("a\u200B\u0007\u2066b.csv")).toBe("ab.csv");
  expect(plainName("Zoé Lebrun.csv")).toBe("Zoé Lebrun.csv");
});

// The text of a button changes colour at once when it becomes active again:
// a background that fades from transparent leaves it unreadable for a moment
// (measured: 1.1 then 2.9 against the 4.5 required, light and dark).
describe("buttons", () => {
  it("never fade their background", async () => {
    const { readFileSync } = await import("node:fs");
    const css = readFileSync("src/styles/controls.css", "utf8");
    const rules = [...css.matchAll(/([^{}]+)\{([^{}]*)\}/g)].filter(([, selector]) => /\.btn\b/.test(selector!));
    expect(rules.length).toBeGreaterThan(5);
    for (const [, selector, body] of rules) {
      const fades = /transition[^;]*\b(background|color|all)\b/.test(body!);
      expect(fades, selector!.trim()).toBe(false);
    }
  });
});
