import { describe, expect, it } from "vitest";
import { countByType, safeTitle } from "../src/lib/tokens/describe";

describe("safeTitle", () => {
  it.each([
    ["<PERSON_1> (<EMAIL_ADDRESS_1>, <PHONE_NUMBER_1>) ne joint plus <IP_INTERNAL_1>. Que vérifier en premier ?", "Que vérifier en premier ?"],
    ["VPN en panne chez <PERSON_1>", "VPN en panne chez …"],
    ["<PERSON_1> (<EMAIL_ADDRESS_1>) ne joint plus le serveur <IP_INTERNAL_1>.", "ne joint plus le serveur …"],
    ["Bonjour,\n\nPeux-tu relire ce texte ?", "Peux-tu relire ce texte ?"],
    ["```\nuser=<SYSTEM_USER_1> failed login\n```\nPourquoi cette erreur ?", "Pourquoi cette erreur ?"],
    ["<PERSON_1>", "Conversation"],
    ["", "Conversation"],
  ])("%j becomes %j", (masked, title) => {
    expect(safeTitle(masked, "Conversation")).toBe(title);
  });

  it("cuts long titles on a word", () => {
    const title = safeTitle("Peux-tu réécrire entièrement cette procédure de sauvegarde pour les équipes de nuit", "x");
    expect(title.length).toBeLessThanOrEqual(65);
    expect(title).toMatch(/\S…$/);
  });
});

it("counts each type once per appearance", () => {
  expect(countByType("<PERSON_1> et <PERSON_2> via <IP_INTERNAL_1>, <PERSON_1>")).toEqual({ PERSON: 3, IP_INTERNAL: 1 });
});
