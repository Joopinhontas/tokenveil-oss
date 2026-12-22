/** Loaded on demand: most conversations have no code. */
import core from "highlight.js/lib/core";
import bash from "highlight.js/lib/languages/bash";
import css from "highlight.js/lib/languages/css";
import diff from "highlight.js/lib/languages/diff";
import dockerfile from "highlight.js/lib/languages/dockerfile";
import go from "highlight.js/lib/languages/go";
import ini from "highlight.js/lib/languages/ini";
import java from "highlight.js/lib/languages/java";
import javascript from "highlight.js/lib/languages/javascript";
import json from "highlight.js/lib/languages/json";
import nginx from "highlight.js/lib/languages/nginx";
import php from "highlight.js/lib/languages/php";
import powershell from "highlight.js/lib/languages/powershell";
import python from "highlight.js/lib/languages/python";
import rust from "highlight.js/lib/languages/rust";
import sql from "highlight.js/lib/languages/sql";
import typescript from "highlight.js/lib/languages/typescript";
import xml from "highlight.js/lib/languages/xml";
import yaml from "highlight.js/lib/languages/yaml";

const languages = {
  bash, css, diff, dockerfile, go, ini, java, javascript, json, nginx, php, powershell, python, rust, sql, typescript,
  xml, yaml,
};
for (const [name, language] of Object.entries(languages)) core.registerLanguage(name, language);

/** Returns HTML made by highlight.js from escaped text, or null for an unknown language. */
export function highlight(code: string, language: string): DocumentFragment | null {
  if (!core.getLanguage(language)) return null;
  const { value } = core.highlight(code, { language, ignoreIllegals: true });
  const template = document.createElement("template");
  template.innerHTML = value;
  return template.content;
}
