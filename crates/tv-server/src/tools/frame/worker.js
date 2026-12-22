// Runs one Python program, then is thrown away. It lives in a worker of the
// isolated frame: no page, no document, no network.
"use strict";

// What stays of the browser: the language itself, and what Pyodide needs to
// start. The policy of the frame already forbids the network, but Firefox 150
// does not apply it to EventSource and FontFace in a worker, and a program that
// got out of Python would find them. So everything that is not listed is
// removed before anything else is loaded, whatever browsers add one day.
const KEPT = new Set(`
  globalThis self undefined NaN Infinity Object Function Array Number Boolean String Symbol BigInt
  Math JSON Intl Date RegExp Promise Proxy Reflect Atomics Iterator Map Set WeakMap WeakSet WeakRef
  FinalizationRegistry Error AggregateError EvalError RangeError ReferenceError SyntaxError TypeError
  URIError SuppressedError InternalError DisposableStack AsyncDisposableStack ArrayBuffer
  SharedArrayBuffer DataView Int8Array Uint8Array Uint8ClampedArray Int16Array Uint16Array
  Float16Array Int32Array Uint32Array Float32Array Float64Array BigInt64Array BigUint64Array
  parseFloat parseInt isNaN isFinite decodeURI decodeURIComponent encodeURI encodeURIComponent escape
  unescape eval WebAssembly constructor toString toLocaleString valueOf hasOwnProperty isPrototypeOf
  propertyIsEnumerable __proto__ __defineGetter__ __defineSetter__ __lookupGetter__ __lookupSetter__
  addEventListener removeEventListener dispatchEvent onmessage onerror onunhandledrejection
  onrejectionhandled WorkerGlobalScope DedicatedWorkerGlobalScope EventTarget Event MessageEvent
  ErrorEvent PromiseRejectionEvent MessageChannel MessagePort DOMException AbortController AbortSignal
  Response Headers ReadableStream URL URLSearchParams TextEncoder TextDecoder setTimeout clearTimeout
  setInterval clearInterval queueMicrotask structuredClone performance crypto console location
`.trim().split(/\s+/));

/** Takes the rest away. Returns what could not be removed. */
const lockDown = () => {
  const left = [];
  for (let level = self; level && level !== Object.prototype; level = Object.getPrototypeOf(level)) {
    for (const name of Object.getOwnPropertyNames(level)) {
      if (KEPT.has(name)) continue;
      if (Reflect.deleteProperty(level, name)) continue;
      // Old browsers have constants that cannot be removed.
      if (typeof self[name] !== "number") left.push(name);
    }
  }
  return left;
};

const PAGE = 65536;
const LONGEST_OUTPUT = 60000;
const FILES = 20;
const LARGEST_FILE = 20 * 1024 * 1024;

self.onmessage = async ({ data }) => {
  self.onmessage = null;
  const { runtime, files, code, memory } = data;
  const say = self.postMessage.bind(self);
  const left = lockDown();
  if (left.length > 0) {
    say({ state: "failed", reason: "load", detail: `still there: ${left.join(", ")}` });
    return;
  }
  // Pyodide looks for it to know that it is in a worker.
  self.importScripts = () => {
    throw new TypeError("There is no network here.");
  };
  self.navigator = Object.freeze({ language: "en", languages: ["en"], userAgent: "" });
  // Pyodide asks for its files as a page would. They are already here, and
  // nothing else can be asked for.
  self.fetch = async (address) => {
    const name = String(address?.url ?? address).split("/").pop();
    const file = Object.hasOwn(runtime, name) ? runtime[name] : null;
    if (!file) throw new TypeError("There is no network here.");
    return new Response(file.bytes, { headers: { "content-type": file.type } });
  };
  const grow = WebAssembly.Memory.prototype.grow;
  let full = false;
  WebAssembly.Memory.prototype.grow = function (pages) {
    if (this.buffer.byteLength + pages * PAGE > memory) {
      full = true;
      throw new RangeError("too much memory");
    }
    return grow.call(this, pages);
  };

  let output = "";
  let cut = false;
  const write = (line) => {
    if (output.length < LONGEST_OUTPUT) output += line + "\n";
    else cut = true;
  };
  let python;
  try {
    const [{ loadPyodide }, { default: createPyodideModule }] = await Promise.all([
      import(runtime["pyodide.mjs"].address),
      import(runtime["pyodide.asm.mjs"].address),
    ]);
    python = await loadPyodide({
      indexURL: "runtime:///",
      createPyodideModule,
      lockFileContents: new TextDecoder().decode(runtime["pyodide-lock.json"].bytes),
      packageBaseUrl: "runtime:///",
      stdin: () => null,
      stdout: write,
      stderr: write,
      // What "import js" shows to the program.
      jsglobals: Object.create(null),
    });
    python.FS.mkdirTree("/data");
    python.FS.mkdirTree("/output");
    for (const file of files) python.FS.writeFile(`/data/${file.name}`, new Uint8Array(file.bytes));
    python.FS.chdir("/output");
  } catch (error) {
    say({ state: "failed", reason: full ? "memory" : "load", detail: String(error) });
    return;
  }
  say({ state: "running" });

  let error = null;
  try {
    await python.runPythonAsync(code, { filename: "program.py" });
    python.runPython("import sys; sys.stdout.flush(); sys.stderr.flush()");
  } catch (problem) {
    // The part of the trace that belongs to the program.
    const lines = String(problem?.message ?? problem).trimEnd().split("\n");
    const first = lines.findIndex((line) => line.includes('"program.py"'));
    error = first > 0 ? [lines[0], ...lines.slice(first)].join("\n") : lines.join("\n");
    error = error.slice(-LONGEST_OUTPUT);
  }
  if (cut) output += "(cut here, the rest is too long)\n";

  const made = [];
  const transfer = [];
  try {
    for (const name of python.FS.readdir("/output")) {
      const path = `/output/${name}`;
      const { mode, size } = python.FS.stat(path);
      if (!python.FS.isFile(mode) || size > LARGEST_FILE || made.length >= FILES) continue;
      const bytes = python.FS.readFile(path).slice().buffer;
      made.push({ name, size, bytes });
      transfer.push(bytes);
    }
  } catch {
    // The program removed the directory: it made no file.
  }
  if (full && error) {
    say({ state: "failed", reason: "memory", detail: error });
    return;
  }
  say({ state: "done", output, error, files: made }, transfer);
};
