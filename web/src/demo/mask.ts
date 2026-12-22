/**
 * A toy stand-in for the detection engine, only for the labelled demonstration
 * that runs in the browser. The real engine is on the server.
 */
const RULES: [type: string, pattern: RegExp][] = [
  ["EMAIL_ADDRESS", /[\w.+-]+@[\w-]+(?:\.[\w-]+)+/g],
  ["IBAN_CODE", /\b[A-Z]{2}\d{2}(?: ?[A-Z0-9]{4}){3,7}(?: ?[A-Z0-9]{1,3})?\b/g],
  ["PHONE_NUMBER", /(?:\+33 ?|\b0)[1-9](?:[ .-]?\d{2}){4}\b/g],
  ["IP_INTERNAL", /\b(?:10|192\.168|172\.(?:1[6-9]|2\d|3[01]))(?:\.\d{1,3}){2,3}\b/g],
  ["IP_ADDRESS", /\b(?:\d{1,3}\.){3}\d{1,3}\b/g],
  ["PERSON", /\b(?:Claire Morel|Hugo Lefèvre|Nadia Benali|Étienne Garnier|Sophie Lambert)\b/g],
  ["LOCATION", /\b(?:Lyon|Grenoble|Paris|Nantes)\b/g],
];

export class Masker {
  readonly tokens = new Map<string, string>();
  readonly #counters = new Map<string, number>();

  mask(text: string): string {
    return RULES.reduce((masked, [type, pattern]) => masked.replace(pattern, (value) => this.#token(type, value)), text);
  }

  restore(masked: string): string {
    const values = new Map([...this.tokens].map(([value, token]) => [token, value]));
    return masked.replace(/<[A-Z_]+_\d+>/g, (token) => values.get(token) ?? token);
  }

  #token(type: string, value: string): string {
    const known = this.tokens.get(value);
    if (known) return known;
    const number = (this.#counters.get(type) ?? 0) + 1;
    this.#counters.set(type, number);
    const token = `<${type}_${number}>`;
    this.tokens.set(value, token);
    return token;
  }
}
