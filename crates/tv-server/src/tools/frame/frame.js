// The only script of the isolated frame, after WORKER, the text of worker.js. It receives everything from the page
// through one port, starts a worker for one program, and says how it went.
addEventListener("message", (event) => {
  // The page is the only one that holds this frame.
  if (event.source !== parent || !event.ports[0]) return;
  const port = event.ports[0];
  const { runtime, limits, files, code } = event.data;
  for (const name of Object.keys(runtime)) {
    if (name.endsWith(".mjs")) {
      const script = new Blob([runtime[name].bytes], { type: "text/javascript" });
      runtime[name].address = URL.createObjectURL(script);
    }
  }
  const script = URL.createObjectURL(new Blob([WORKER], { type: "text/javascript" }));
  const python = new Worker(script);
  let timer = 0;
  const end = (message, transfer = []) => {
    clearTimeout(timer);
    python.terminate();
    port.postMessage(message, transfer);
  };
  const within = (time, reason) => {
    clearTimeout(timer);
    timer = setTimeout(() => end({ state: "failed", reason }), time);
  };
  python.onmessage = ({ data }) => {
    if (data.state === "running") {
      within(limits.run, "timeout");
      port.postMessage({ state: "running" });
    } else {
      end(data, (data.files ?? []).map((file) => file.bytes));
    }
  };
  python.onerror = (error) => end({ state: "failed", reason: "load", detail: error.message ?? "" });
  within(limits.load, "load");
  python.postMessage({ runtime, files, code, memory: limits.memory });
}, { once: true });
