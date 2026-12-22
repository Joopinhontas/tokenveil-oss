import { expect, it } from "vitest";
import { readEvents } from "../src/lib/api/sse";

const EVENTS = ['{"text":"Voilà <PERS"}', '{"text":"Voilà <PERSON_1>, été 😀"}', '{"done":true}'];
const bytes = new TextEncoder().encode(EVENTS.map((event) => `data: ${event}\n\n`).join(""));

async function read(chunks: Uint8Array[]): Promise<string[]> {
  const body = new ReadableStream<Uint8Array>({
    start(controller) {
      for (const chunk of chunks) controller.enqueue(chunk);
      controller.close();
    },
  });
  const events: string[] = [];
  for await (const event of readEvents(body)) events.push(event);
  return events;
}

it("gives the same events wherever the network cuts them", async () => {
  for (let size = 1; size <= bytes.length; size++) {
    const chunks: Uint8Array[] = [];
    for (let at = 0; at < bytes.length; at += size) chunks.push(bytes.slice(at, at + size));
    expect(await read(chunks), `chunks of ${size}`).toEqual(EVENTS);
  }
});

it("reads CRLF, comments and a last event without a blank line", async () => {
  expect(await read([new TextEncoder().encode(": ping\r\n\r\ndata: a\r\ndata: b\r\n\r\nevent: x\n\ndata: c")])).toEqual(["a\nb", "c"]);
});
