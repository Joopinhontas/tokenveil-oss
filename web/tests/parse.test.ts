import { describe, expect, it } from "vitest";
import { holdBackPartialToken, parseMasked, tokenType } from "../src/lib/tokens/parse";

const tokens = (text: string, known?: Map<string, string>) =>
  parseMasked(text, known).flatMap((part) => (part.kind === "token" ? [part.token] : []));

describe("parseMasked", () => {
  it("finds tokens and keeps every character around them", () => {
    const text = "Écris à <PERSON_1>(<EMAIL_ADDRESS_12>), <AMOUNT_THOUSANDS_2>.";
    expect(tokens(text)).toEqual(["<PERSON_1>", "<EMAIL_ADDRESS_12>", "<AMOUNT_THOUSANDS_2>"]);
    expect(parseMasked(text).map((part) => (part.kind === "text" ? part.text : part.raw)).join("")).toBe(text);
  });

  it("leaves markup and comparisons alone", () => {
    expect(tokens("<div> a < b > c <Person_1> <PERSON_> <PERSON>")).toEqual([]);
  });

  it("recognises an altered token only when it is known", () => {
    const known = new Map([["<PERSON_1>", "Claire Morel"]]);
    for (const altered of ["<Person_1>", "< PERSON_1 >", "&lt;PERSON_1&gt;", "\\<PERSON\\_1\\>", "<PERSON 1>", "<PERSON-1>"]) {
      expect(tokens(altered, known), altered).toEqual(["<PERSON_1>"]);
      expect(tokens(altered), altered).toEqual([]);
    }
    expect(tokens("<PERSON_2x>", known)).toEqual([]);
  });

  it("gives the type of a token", () => {
    expect(tokenType("<IP_INTERNAL_31>")).toBe("IP_INTERNAL");
  });
});

describe("holdBackPartialToken", () => {
  it("never shows half a token, whatever the cut", () => {
    const text = "Appelle <PHONE_NUMBER_1> demain";
    const start = text.indexOf("<");
    const end = text.indexOf(">");
    for (let cut = start + 1; cut <= end; cut++) expect(holdBackPartialToken(text.slice(0, cut))).toBe("Appelle ");
    expect(holdBackPartialToken(text.slice(0, end + 1))).toBe("Appelle <PHONE_NUMBER_1>");
  });

  it("keeps ordinary text", () => {
    for (const text of ["a < b", "x <= 3", "R&D", "<div", "fini"]) expect(holdBackPartialToken(text)).toBe(text);
  });
});
