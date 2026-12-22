/** One value per line, without blanks or doubles. */
export function toLines(text: string): string[] {
  return [...new Set(text.split("\n").map((line) => line.trim()).filter(Boolean))];
}

/** The text of a file: spreadsheets still write the older encodings of Windows. Null for something else than a text. */
export function decodeText(bytes: Uint8Array): string | null {
  const is16 = bytes[0] === 0xff && bytes[1] === 0xfe;
  if (!is16 && bytes.includes(0)) return null;
  if (is16) return new TextDecoder("utf-16le").decode(bytes);
  try {
    return new TextDecoder("utf-8", { fatal: true }).decode(bytes);
  } catch {
    return new TextDecoder("windows-1252").decode(bytes);
  }
}
