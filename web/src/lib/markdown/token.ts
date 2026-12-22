import { familyOf } from "../tokens/families";
import { tokenType } from "../tokens/parse";
import { i18n } from "../i18n/index.svelte";
import type { Masked } from "./sentinels";

/** Builds the two faces of a masked value. Styles are in styles/token.css. */
export function tokenElement({ token, value }: Masked): HTMLElement {
  const element = document.createElement("span");
  element.className = "tk";
  element.dataset.token = token;
  element.dataset.family = familyOf(tokenType(token));

  if (value === null) {
    element.dataset.lost = "";
  } else {
    const real = document.createElement("span");
    real.className = "tk-real";
    real.textContent = value;
    element.append(real);
  }

  const veil = document.createElement("span");
  veil.className = "tk-veil";
  const open = document.createElement("i");
  open.textContent = "<";
  const close = document.createElement("i");
  close.textContent = ">";
  veil.append(open, token.slice(1, -1), close);

  const spoken = document.createElement("span");
  spoken.className = "sr-only";
  spoken.textContent = ` (${i18n.t.token.masked})`;
  element.append(veil, spoken);
  return element;
}
