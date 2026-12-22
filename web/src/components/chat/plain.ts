import type { Action } from "svelte/action";
import { tokenElement } from "../../lib/markdown/token";
import type { Segment } from "../../lib/tokens/align";

/** Writes plain text with its masked values as elements that have two faces. */
export const plain: Action<HTMLElement, readonly Segment[]> = (node, segments) => {
  const update = (next: readonly Segment[]) =>
    node.replaceChildren(...next.map((part) => (part.kind === "text" ? part.text : tokenElement(part))));
  update(segments);
  return { update };
};
