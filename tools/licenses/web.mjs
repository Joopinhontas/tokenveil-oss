// Writes the licences of the npm packages inside the web application:
//   cd web && node ../tools/licenses/web.mjs > licences.txt
// The list comes from a real build: what is only a tool does not appear, and a
// package that brings no licence file stops the script.
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join, relative } from "node:path";
import { pathToFileURL } from "node:url";

const root = process.cwd();
const vite = createRequire(join(root, "package.json")).resolve("vite");
const { build } = await import(pathToFileURL(vite));

const sources = new Set();
const collect = {
  name: "collect-sources",
  generateBundle(_, bundle) {
    for (const file of Object.values(bundle)) {
      for (const [id, module] of Object.entries(file.modules ?? {})) {
        if (module.renderedLength > 0) sources.add(id);
      }
      for (const name of file.originalFileNames ?? []) sources.add(join(root, name));
    }
  },
};
await build({ root, logLevel: "error", build: { write: false }, plugins: [collect] });

const packages = new Map();
for (const source of sources) {
  if (!source.includes("/node_modules/")) continue;
  let directory = dirname(source.replace(/^\0/, "").split("?")[0]);
  // Some packages have other package.json files inside, without a name.
  const isPackage = () => {
    const file = join(directory, "package.json");
    return existsSync(file) && JSON.parse(readFileSync(file, "utf8")).version;
  };
  while (!isPackage() && directory !== root) directory = dirname(directory);
  if (directory === root) throw new Error(`no package found for ${relative(root, source)}`);
  packages.set(directory, JSON.parse(readFileSync(join(directory, "package.json"), "utf8")));
}
const names = [...packages.values()].map(({ name }) => name);
for (const expected of ["svelte", "@fontsource-variable/archivo"]) {
  if (!names.includes(expected)) throw new Error(`${expected} not found: the list is incomplete`);
}

const out = [
  "Licences of the web application",
  "===============================",
  "",
  "The packages below are inside the pages that TokenVeil serves.",
];
const sorted = [...packages].sort(([, a], [, b]) => (a.name < b.name ? -1 : 1));
for (const [directory, { name, version, license }] of sorted) {
  const texts = readdirSync(directory).filter((file) => /^(licen[cs]e|notice|copying)/i.test(file));
  if (!license || texts.length === 0) throw new Error(`${name} has no licence`);
  out.push("", `${name} ${version} (${license})`, "-".repeat(60));
  for (const file of texts.sort()) out.push("", readFileSync(join(directory, file), "utf8").trim());
}
process.stdout.write(`${out.join("\n")}\n`);
