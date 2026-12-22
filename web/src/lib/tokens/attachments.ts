import type { Segment } from "./align";

/** Files travel inside the message, after this line. The server and older conversations use the same one. */
export const attachmentHeader = (ext: string) => `[Document joint (${ext.toUpperCase()})]\n`;
const HEADER = /(?:^|\n{1,2})\[Document joint \(([A-Z0-9]{1,5})\)\]\n/;

export interface MessagePart {
  /** Null for what the person typed. */
  file: string | null;
  segments: Segment[];
}

export function withAttachments(text: string, files: readonly { ext: string; text: string }[]): string {
  return [text.trimEnd(), ...files.map((file) => attachmentHeader(file.ext) + file.text)].filter(Boolean).join("\n\n");
}

/** Separates what was typed from the files, to display them folded. */
export function splitAttachments(segments: readonly Segment[]): MessagePart[] {
  const parts: MessagePart[] = [{ file: null, segments: [] }];
  for (const segment of segments) {
    if (segment.kind === "masked") {
      parts.at(-1)!.segments.push(segment);
      continue;
    }
    let rest = segment.text;
    let header: RegExpExecArray | null;
    while ((header = HEADER.exec(rest))) {
      const before = rest.slice(0, header.index);
      if (before) parts.at(-1)!.segments.push({ kind: "text", text: before });
      parts.push({ file: header[1]!, segments: [] });
      rest = rest.slice(header.index + header[0].length);
    }
    if (rest) parts.at(-1)!.segments.push({ kind: "text", text: rest });
  }
  return parts.filter((part) => part.segments.length > 0);
}
