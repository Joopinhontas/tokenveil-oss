import { describe, expect, it } from "vitest";
import { align, markKnown, pairsOf } from "../src/lib/tokens/align";

const values = (masked: string, real: string, known?: Map<string, string>) =>
  Object.fromEntries(pairsOf(align(masked, real, known) ?? []));

describe("align", () => {
  it("finds the value behind each token", () => {
    expect(values("Bonjour <PERSON_1>, ton IP est <IP_INTERNAL_1>.", "Bonjour Claire Morel, ton IP est 10.24.8.31.")).toEqual({
      "<PERSON_1>": "Claire Morel",
      "<IP_INTERNAL_1>": "10.24.8.31",
    });
  });

  it("settles neighbours by the shape of the values", () => {
    expect(values("<PERSON_1> <EMAIL_ADDRESS_1>", "Claire de la Rochebrune claire@vauban.example")).toEqual({
      "<PERSON_1>": "Claire de la Rochebrune",
      "<EMAIL_ADDRESS_1>": "claire@vauban.example",
    });
  });

  it("uses the same value for the same token", () => {
    expect(values("<PERSON_1> et <PERSON_1>", "Hugo Lefèvre et Hugo Lefèvre")).toEqual({ "<PERSON_1>": "Hugo Lefèvre" });
  });

  it("works line by line and keeps the text whole", () => {
    const real = "Nom : Claire Morel\n\nServeur : srv-web-02\nFin";
    const segments = align("Nom : <PERSON_1>\n\nServeur : <HOSTNAME_1>\nFin", real)!;
    expect(segments.map((s) => (s.kind === "text" ? s.text : s.value)).join("")).toBe(real);
  });

  it("prefers no answer to a wrong one", () => {
    expect(align("Bonjour <PERSON_1>.", "Un texte qui n'a rien à voir")).toBeNull();
  });

  it("stays fast on a hostile text", () => {
    const masked = Array.from({ length: 40 }, (_, i) => `<PERSON_${i}>`).join(" ");
    const started = performance.now();
    align(masked, "a ".repeat(400));
    expect(performance.now() - started).toBeLessThan(500);
  });
});

it("marks known values in a reply that is being written", () => {
  const segments = markKnown("Claire Morel doit relancer 10.24.8.31.", new Map([["<PERSON_1>", "Claire Morel"], ["<IP_INTERNAL_1>", "10.24.8.31"]]));
  expect(segments.filter((s) => s.kind === "masked")).toHaveLength(2);
});
