import { fr, type Dictionary } from "./fr";
import { browserLang, isLang, LANGUAGES, type Lang } from "./languages";

export { LANGUAGES, type Lang };

class I18n {
  lang = $state<Lang>("fr");
  t = $state.raw<Dictionary>(fr);

  /** The language a person chose, or the one of the browser when they chose none. */
  async follow(choice: string | undefined): Promise<void> {
    await this.use(isLang(choice) ? choice : browserLang());
  }

  async use(lang: Lang): Promise<void> {
    this.t = await LANGUAGES[lang].load();
    this.lang = lang;
    document.documentElement.lang = lang;
  }

  /** Readable name of a token type, including the ones a company invents. */
  type(type: string): string {
    const known = this.t.types[type];
    if (known) return known;
    if (type.startsWith("AMOUNT_")) return this.t.types.TRANSACTION_AMOUNT!;
    const words = type.replaceAll("_", " ").toLowerCase();
    return words.charAt(0).toUpperCase() + words.slice(1);
  }
}

export const i18n = new I18n();
