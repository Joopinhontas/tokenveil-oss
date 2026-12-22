// A pretend AI provider for demonstrations and tests, in the OpenAI format: no account, no network.
// Usage: node demo/provider.mjs [port]. Then connect it as "Local or OpenAI-compatible model".
// It repeats the masked text it received, so that its tokens come back and can be restored.
// A message that holds "Panne fournisseur" gets an error, to see what a failing provider looks like.
// One that holds "Prends ton temps" gets its reply slowly, to see others wait for it.
// With the tools on, it obeys a line "Sur le web : <words>" and a block of Python after "Exécute :",
// wherever it reads them in a message or a document. It also obeys a line "Utilise <tool> : <JSON>"
// for the tools of connectors, even in the result of another tool: the worst a hostile text can hope for.
// "Coupe ta réponse" gets a reply that stops before its end, and "Refuse les connecteurs" a refusal
// as long as the request offers the tools of connectors.
// Asked for what to remember, it picks the sentences that begin with "Je préfère" or "On a décidé".
// It is also a pretend SearXNG at the same address (/search), and GET /received gives the last
// requests it got, so that a test can see what left.
import { createServer } from "node:http";

const port = Number(process.argv[2] ?? 18605);
const MODEL = "demo-ai";
const textOf = (content) => (typeof content === "string" ? content : content.map((part) => part.text ?? "").join(""));

const received = [];
const call = (name, input) => ({ id: `call-${received.length}`, type: "function", function: { name, arguments: JSON.stringify(input) } });
function wanted(text, tools) {
  const words = /^Sur le web : (.+)$/m.exec(text)?.[1];
  if (words && tools.includes("search_web")) return [call("search_web", { query: words })];
  const code = /Exécute :\s*```python\n([^]*?)```/.exec(text)?.[1];
  if (code && tools.includes("run_code")) return [call("run_code", { code })];
  return used(text, tools);
}
function used(text, tools) {
  const [, name, input] = /^Utilise (\w+) : (\{.+\})$/m.exec(text) ?? [];
  const tool = name && tools.find((one) => one.endsWith(`_${name}`));
  return tool ? [call(tool, JSON.parse(input))] : [];
}
const page = (url, title, content) => ({ url, title, content, engine: "demo" });
const pages = (words) => [
  page("https://transports.example/horaires", "Horaires des transports", `Réponse publique pour « ${words} ». Contact : Nadia Benali.`),
  page("https://annuaire.example/lyon", "Annuaire des gares", "Adresses et numéros des gares."),
  page("javascript:alert(1)", "Piège", "Cette adresse ne doit jamais devenir un lien."),
];

createServer(async (req, res) => {
  const json = (status, value) => {
    res.writeHead(status, { "content-type": "application/json" });
    res.end(JSON.stringify(value));
  };
  if (req.url === "/received") return json(200, received);
  if (req.method === "GET") return json(200, { object: "list", data: [{ id: MODEL, object: "model" }] });
  let body = "";
  for await (const chunk of req) body += chunk;
  received.push(body);
  received.splice(0, received.length - 200);
  if (req.url.startsWith("/search")) return json(200, { results: pages(new URLSearchParams(body).get("q")) });
  const { messages, stream, tools = [] } = JSON.parse(body);
  const last = messages.at(-1);
  const asked = textOf(last.content ?? "");
  const notes = textOf(messages[0].content ?? "").includes("keep notes for their next conversations");
  if (asked.includes("Panne fournisseur")) return json(503, { error: { message: "simulated failure" } });

  const names = tools.map((tool) => tool.function.name);
  const plugged = names.some((name) => !["search_web", "run_code"].includes(name));
  if (plugged && JSON.stringify(messages).includes("Refuse les connecteurs")) return json(400, { error: { message: "simulated refusal" } });
  const calls = last.role === "tool" ? used(asked, names) : wanted(asked, names);
  const reply = notes ? JSON.stringify(asked.match(/(?:Je préfère|On a décidé)[^.\n]+/g) ?? []) : calls.length ? "Je regarde." : `Je suis l'IA de démonstration. Voici ce que j'ai reçu :\n\n${asked}`;
  const usage = { prompt_tokens: Math.ceil(body.length / 4), completion_tokens: Math.ceil(reply.length / 4) };
  usage.total_tokens = usage.prompt_tokens + usage.completion_tokens;
  const facts = { id: "demo", model: MODEL };
  if (!stream) {
    const message = { role: "assistant", content: reply };
    return json(200, { ...facts, object: "chat.completion", choices: [{ index: 0, message, finish_reason: "stop" }], usage });
  }
  res.writeHead(200, { "content-type": "text/event-stream" });
  const event = (delta, finish_reason = null) =>
    res.write(`data: ${JSON.stringify({ ...facts, object: "chat.completion.chunk", choices: [{ index: 0, delta, finish_reason }] })}\n\n`);
  const slow = asked.includes("Prends ton temps");
  for (const piece of reply.match(/[^]{1,12}/g)) {
    if (slow) await new Promise((resolve) => setTimeout(resolve, 150));
    if (res.destroyed) return;
    event({ content: piece });
  }
  if (calls.length) event({ tool_calls: calls.map((one, index) => ({ index, ...one })) }, "tool_calls");
  else event({}, asked.includes("Coupe ta réponse") ? "length" : "stop");
  res.write(`data: ${JSON.stringify({ ...facts, object: "chat.completion.chunk", choices: [], usage })}\n\n`);
  res.end("data: [DONE]\n\n");
}).listen(port, "127.0.0.1", () => console.log(`Pretend provider on http://127.0.0.1:${port}/v1`));
