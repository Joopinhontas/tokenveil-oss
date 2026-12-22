// Fails when the JavaScript loaded on first paint goes over the budget.
import { readFile } from "node:fs/promises";
import { gzipSync } from "node:zlib";

const BUDGET = 150 * 1024;
const dist = new URL("../dist/", import.meta.url);
const html = await readFile(new URL("index.html", dist), "utf8");
const scripts = [...html.matchAll(/(?:src|href)="\/?([^"]+\.js)"/g)].map((match) => match[1]);

let total = 0;
for (const script of scripts) {
  const size = gzipSync(await readFile(new URL(script, dist))).length;
  total += size;
  console.log(`${script}: ${(size / 1024).toFixed(1)} KB gzip`);
}
console.log(`Initial JavaScript: ${(total / 1024).toFixed(1)} KB of ${BUDGET / 1024} KB`);
if (!scripts.length || total > BUDGET) process.exit(1);
