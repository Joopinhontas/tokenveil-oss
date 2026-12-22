import { Check, Copy, createElement } from "lucide";
import type { Action } from "svelte/action";
import { i18n } from "../i18n/index.svelte";
import type { Segment } from "../tokens/align";
import { copyText } from "../util/browser";
import { renderBlock, restoreText, splitBlocks } from "./render";
import { Registry, toSource } from "./sentinels";

interface Parameters {
  segments: readonly Segment[];
  /** True once the reply is complete: code gets its colours then. */
  finished: boolean;
}

/**
 * Renders Markdown in an element. While a reply is being written, the blocks
 * that did not change are kept: only the end of the text is rendered again.
 */
export const markdown: Action<HTMLElement, Parameters> = (node, parameters) => {
  const registry = new Registry();
  let blocks: { raw: string; nodes: ChildNode[] }[] = [];

  function update({ segments, finished }: Parameters) {
    const tokens = splitBlocks(segments, registry);
    let same = 0;
    while (same < blocks.length && same < tokens.length && blocks[same]!.raw === tokens[same]!.raw) same++;
    for (const block of blocks.slice(same)) for (const child of block.nodes) child.remove();
    blocks = blocks.slice(0, same);
    for (const token of tokens.slice(same)) {
      const fragment = renderBlock(token, registry);
      const nodes = [...fragment.childNodes];
      node.append(fragment);
      blocks.push({ raw: token.raw, nodes });
    }
    if (finished) void finishCode(node, registry);
  }

  update(parameters);
  return { update };
};

async function finishCode(root: HTMLElement, registry: Registry): Promise<void> {
  const blocks = [...root.querySelectorAll<HTMLElement>("pre > code")].filter((code) => !code.closest(".md-code"));
  if (!blocks.length) return;
  for (const code of blocks) frame(code);
  const { highlight } = await import("./highlight");
  for (const code of blocks) {
    const language = code.className.replace("language-", "");
    if (!language || !code.isConnected) continue;
    const colored = highlight(markedText(code, registry), language);
    if (!colored) continue;
    restoreText(colored, registry);
    code.replaceChildren(colored);
  }
}

/** The text of a block with its markers back, so that the highlighter sees one character run per value. */
function markedText(code: HTMLElement, registry: Registry): string {
  const copy = code.cloneNode(true) as HTMLElement;
  for (const element of copy.querySelectorAll<HTMLElement>(".tk")) {
    const token = element.dataset.token!;
    const value = element.querySelector(".tk-real")?.textContent ?? null;
    element.replaceWith(toSource([{ kind: "masked", token, value }], registry));
  }
  return copy.textContent ?? "";
}

/** Title bar with the language and a copy button that follows the current view. */
function frame(code: HTMLElement): void {
  const pre = code.parentElement!;
  const box = document.createElement("div");
  box.className = "md-code";
  const bar = document.createElement("div");
  bar.className = "md-code-bar";
  const language = document.createElement("span");
  language.textContent = code.className.replace("language-", "");
  const button = document.createElement("button");
  button.type = "button";
  button.className = "icon-btn";
  button.ariaLabel = i18n.t.thread.copyCode;
  button.title = i18n.t.thread.copyCode;
  const icon = (shape: typeof Copy) => createElement(shape, { width: 15, height: 15, "stroke-width": 1.75 });
  button.append(icon(Copy));
  button.addEventListener("click", () => {
    const veiled = code.closest("[data-view]")?.getAttribute("data-view") === "veiled";
    void copyText(visibleText(code, veiled)).then((copied) => {
      if (!copied) return;
      button.replaceChildren(icon(Check));
      setTimeout(() => button.replaceChildren(icon(Copy)), 1600);
    });
  });
  bar.append(language, button);
  pre.replaceWith(box);
  pre.tabIndex = 0;
  box.append(bar, pre);
}

/** Text of an element as the current view shows it. */
export function visibleText(element: Node, veiled: boolean): string {
  const copy = element.cloneNode(true) as ParentNode & Node;
  for (const hidden of copy.querySelectorAll(".sr-only")) hidden.remove();
  for (const token of copy.querySelectorAll(".tk")) {
    const kept = token.querySelector(veiled ? ".tk-veil" : ".tk-real") ?? token.querySelector(".tk-veil");
    token.replaceWith(kept?.textContent ?? "");
  }
  return copy.textContent ?? "";
}
