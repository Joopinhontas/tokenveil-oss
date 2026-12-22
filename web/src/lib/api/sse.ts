export interface Frame {
  name: string;
  /** Null for a comment, which servers send to keep the line open. */
  data: string | null;
}

/** Reads the `data:` events of a Server-Sent Events response. */
export async function* readEvents(body: ReadableStream<Uint8Array>): AsyncGenerator<string> {
  for await (const { data } of readFrames(body)) if (data !== null) yield data;
}

/**
 * Reads the events with their names. Network chunks can cut an event, a line or
 * even a UTF-8 character anywhere.
 */
export async function* readFrames(body: ReadableStream<Uint8Array>): AsyncGenerator<Frame> {
  const reader = body.getReader();
  const decoder = new TextDecoder();
  let buffer = "";
  try {
    for (;;) {
      const { done, value } = await reader.read();
      buffer += done ? decoder.decode() : decoder.decode(value, { stream: true });
      let boundary: RegExpExecArray | null;
      while ((boundary = /\r?\n\r?\n/.exec(buffer))) {
        const block = buffer.slice(0, boundary.index);
        buffer = buffer.slice(boundary.index + boundary[0].length);
        yield frameOf(block);
      }
      if (done) {
        if (buffer) yield frameOf(buffer);
        return;
      }
    }
  } finally {
    reader.releaseLock();
  }
}

function frameOf(block: string): Frame {
  const lines = block.split(/\r?\n/);
  const values = (field: string) =>
    lines.filter((line) => line.startsWith(`${field}:`)).map((line) => line.slice(field.length + 1).replace(/^ /, ""));
  const data = values("data");
  return { name: values("event").at(-1) ?? "message", data: data.length ? data.join("\n") : null };
}
