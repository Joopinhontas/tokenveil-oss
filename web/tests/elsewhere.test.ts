import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { ApiError, setTransport } from "../src/lib/api/client";
import { describeError } from "../src/lib/i18n/errors";
import { elsewhere } from "../src/lib/state/elsewhere.svelte";
import { i18n } from "../src/lib/i18n/index.svelte";

const OPTIONS = { title: " Contrat ", expires: "none", exportable: false };
const calls: { path: string; fields: [string, string][] }[] = [];
let answer: (path: string) => Response;

beforeEach(() => {
  calls.length = 0;
  elsewhere.reset();
  setTransport(async (path, init) => {
    const form = init.body instanceof FormData ? [...init.body.entries()] : [];
    calls.push({ path, fields: form.map(([name, value]) => [name, typeof value === "string" ? value : value.name]) });
    return answer(path);
  });
});
afterEach(() => vi.unstubAllGlobals());

const masked = (file: string | null) => () =>
  Response.json({ share_code: "TV-1", anonymized: "<PERSON_1>", cut: false, detected: { PERSON: 1 }, file, removed: [], notes: [] });

it("sends the choices before the file, then the code of the exchange", async () => {
  answer = masked("eA==");
  await elsewhere.maskFile(new File(["x"], "a.docx"), OPTIONS);
  expect(calls[0]!.fields).toEqual([["title", "Contrat"], ["expires_in_hours", "none"], ["export_allowed", "false"], ["file", "a.docx"]]);
  expect([elsewhere.code, elsewhere.masked, elsewhere.file?.name]).toEqual(["TV-1", "", "a.docx"]);
  elsewhere.adding = true;
  await elsewhere.maskFile(new File(["x"], "b.docx"), OPTIONS);
  expect(calls[1]!.fields).toEqual([["share_code", "TV-1"], ["file", "b.docx"]]);
  expect(elsewhere.adding).toBe(false);
});

it("gives the text of what cannot be written again", async () => {
  // No page to copy from here.
  vi.stubGlobal("navigator", { clipboard: { writeText: async () => undefined } });
  answer = masked(null);
  await elsewhere.maskFile(new File(["x"], "a.pdf"), OPTIONS);
  expect(elsewhere.masked).toBe("<PERSON_1>");
});

it("keeps what was there when a file is refused, and says where the value is", async () => {
  answer = masked("eA==");
  await elsewhere.maskFile(new File(["x"], "a.docx"), OPTIONS);
  answer = () => Response.json({ detail: "x", code: "copy_incomplete", place: "header" }, { status: 400 });
  const refusal = await elsewhere.maskFile(new File(["x"], "b.docx"), OPTIONS).catch((error: unknown) => error);
  expect(refusal).toMatchObject({ code: "copy_incomplete", place: "header" });
  expect(describeError(refusal)).toContain(i18n.t.errors.places.header);
  expect(describeError(new ApiError("", 400, null, "copy_incomplete", null, null, "new"))).toContain(i18n.t.errors.places.other);
  expect([elsewhere.file?.name, elsewhere.busy, elsewhere.reading]).toEqual(["a.docx", false, ""]);
});

it("refuses a file that is too large before it travels", async () => {
  const large = new File([], "a.docx");
  Object.defineProperty(large, "size", { value: 20 * 1024 * 1024 + 1 });
  await expect(elsewhere.maskFile(large, OPTIONS)).rejects.toMatchObject({ status: 413 });
  expect(calls).toEqual([]);
});

it("the last words of a page wait for their answer where it is allowed, and only then", async () => {
  const sent: unknown[] = [];
  let forbidden = false;
  class Request {
    open = (...args: unknown[]) => sent.push(args);
    setRequestHeader = () => {};
    send = (body: string) => {
      if (forbidden) throw new DOMException("", "NetworkError");
      sent.push(body);
    };
  }
  const direct = vi.fn(() => Promise.resolve(new Response()));
  vi.stubGlobal("XMLHttpRequest", Request);
  vi.stubGlobal("fetch", direct);
  vi.resetModules();
  const client = await import("../src/lib/api/client");
  await client.sendLast("/api/x", {});
  expect([sent.length, direct.mock.calls.length]).toEqual([0, 1]);
  window.dispatchEvent(new Event("pagehide"));
  await client.sendLast("/api/x", { a: 1 });
  expect([sent, direct.mock.calls.length]).toEqual([[["POST", "/api/x", false], '{"a":1}'], 1]);
  forbidden = true;
  await client.sendLast("/api/x", {});
  expect(direct).toHaveBeenLastCalledWith("/api/x", expect.objectContaining({ keepalive: true }));
  // A page that comes back from the history of the browser lives again.
  window.dispatchEvent(new Event("pageshow"));
  sent.length = 0;
  await client.sendLast("/api/x", {});
  expect(sent).toEqual([]);
});
