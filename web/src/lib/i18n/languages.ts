import { fr, type Dictionary } from "./fr";

/**
 * Every language of the application. Adding one is one file beside `fr.ts` and
 * one line here: the settings, the dates and the numbers follow this list.
 */
export const LANGUAGES = {
  fr: { name: "Français", locale: "fr-FR", quotes: "«»", load: () => Promise.resolve(fr) },
  en: { name: "English", locale: "en-GB", quotes: "“”", load: () => import("./en").then((file) => file.en) },
  de: { name: "Deutsch", locale: "de-DE", quotes: "„“", load: () => import("./de").then((file) => file.de) },
  es: { name: "Español", locale: "es-ES", quotes: "«»", load: () => import("./es").then((file) => file.es) },
  it: { name: "Italiano", locale: "it-IT", quotes: "«»", load: () => import("./it").then((file) => file.it) },
  nl: { name: "Nederlands", locale: "nl-NL", quotes: "“”", load: () => import("./nl").then((file) => file.nl) },
  pt: { name: "Português", locale: "pt-PT", quotes: "«»", load: () => import("./pt").then((file) => file.pt) },
} satisfies Record<string, Language>;

interface Language {
  /** In the language itself. */
  name: string;
  /** For dates and numbers. */
  locale: string;
  /** Its quotation marks, opening then closing: the only ones its sentences use. */
  quotes: string;
  load: () => Promise<Dictionary>;
}

export type Lang = keyof typeof LANGUAGES;

/** For a browser that asks for none of the languages above. */
const FALLBACK: Lang = "en";

export function isLang(value: string | undefined): value is Lang {
  return value !== undefined && Object.hasOwn(LANGUAGES, value);
}

/** The first language of the browser that the list has: "fr-CA" is served by "fr". */
export function browserLang(wanted: readonly string[] = navigator.languages): Lang {
  for (const tag of wanted) {
    const language = tag.toLowerCase().split("-")[0];
    if (isLang(language)) return language;
  }
  return FALLBACK;
}
