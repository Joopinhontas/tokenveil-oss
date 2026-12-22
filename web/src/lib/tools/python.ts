/**
 * Runs a Python program in a frame that has no origin and no network. Loaded on demand, like
 * the 13 MB of files that the frame needs: they come from this server, and the browser keeps them.
 */
import { request } from "../api/client";
import type { MadeFile, PythonFiles } from "../api/types";

const LIMITS = {
  /** Time to start, then to run, in milliseconds. */
  load: 60_000,
  run: 60_000,
  memory: 1024 ** 3,
};
const FRAME = "/api/python/frame";

/** A file that the program finds in /data. */
export interface GivenFile {
  name: string;
  bytes: ArrayBuffer;
}

export type Ended =
  | { state: "done"; output: string; error: string | null; files: MadeFile[] }
  | { state: "failed"; reason: "timeout" | "memory" | "load" };

type Runtime = Record<string, { bytes: ArrayBuffer; type: string }>;

let runtime: Promise<Runtime> | null = null;

/** The same files serve every program of the page. */
function load(python: PythonFiles): Promise<Runtime> {
  runtime ??= Promise.all(
    python.files.map(async (name) => {
      const response = await request(`/api/python/${python.version}/${name}`);
      const type = response.headers.get("content-type") ?? "";
      return [name, { bytes: await response.arrayBuffer(), type }] as const;
    }),
  )
    .then((files) => Object.fromEntries(files))
    .catch((error: unknown) => {
      runtime = null;
      throw error;
    });
  return runtime;
}

/** Ends when the program does. Aborting `signal` takes the frame away, and the program with it. */
export async function run(
  python: PythonFiles,
  code: string,
  files: GivenFile[],
  onrunning: () => void,
  signal: AbortSignal,
): Promise<Ended> {
  const frame = document.createElement("iframe");
  frame.setAttribute("sandbox", "allow-scripts");
  frame.hidden = true;
  frame.title = "Python";
  const { port1: port, port2: other } = new MessageChannel();
  try {
    const ready = new Promise((resolve) => frame.addEventListener("load", resolve, { once: true }));
    frame.src = FRAME;
    document.body.append(frame);
    const [loaded] = await Promise.all([load(python), ready]);
    return await new Promise<Ended>((resolve, reject) => {
      const stop = () => reject(signal.reason as Error);
      if (signal.aborted) return stop();
      signal.addEventListener("abort", stop, { once: true });
      port.onmessage = ({ data }: MessageEvent<unknown>) => {
        const ended = understood(data);
        if (ended) resolve(ended);
        else onrunning();
      };
      // The frame has no origin, so none can be named. Nobody else can be in it.
      frame.contentWindow?.postMessage({ runtime: loaded, limits: LIMITS, files, code }, "*", [other]);
    });
  } finally {
    frame.remove();
    port.close();
  }
}

/** The name of a file without what a screen does not show, such as the mark that turns "fdp.exe" into "exe.pdf". */
export const plainName = (name: string): string => name.replace(/[\p{Cc}\p{Cf}]/gu, "");

/** The program may have written what comes out of the frame: only what is expected is read. Null when it runs. */
function understood(data: unknown): Ended | null {
  const said = (data && typeof data === "object" ? data : {}) as Record<string, unknown>;
  if (said.state === "running") return null;
  if (said.state !== "done") {
    const reason = said.reason === "timeout" || said.reason === "memory" ? said.reason : "load";
    return { state: "failed", reason };
  }
  const files = (Array.isArray(said.files) ? (said.files as Record<string, unknown>[]) : []).flatMap((file) => {
    const name = typeof file?.name === "string" ? plainName(file.name) : "";
    return name && file.bytes instanceof ArrayBuffer ? [{ name, bytes: file.bytes }] : [];
  });
  return {
    state: "done",
    output: typeof said.output === "string" ? said.output : "",
    error: typeof said.error === "string" ? said.error : null,
    files,
  };
}
