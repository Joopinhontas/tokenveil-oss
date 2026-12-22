import { flushSync } from "svelte";

/** Real or veiled: one switch for the whole application. */
class View {
  veiled = $state(false);

  /** Sweeps the sheet when the browser can. `anchor` keeps the reading position. */
  set(veiled: boolean, anchor?: () => () => void): void {
    if (veiled === this.veiled) return;
    const restore = anchor?.();
    const apply = () => {
      flushSync(() => (this.veiled = veiled));
      restore?.();
    };
    const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
    if (still || !("startViewTransition" in document)) apply();
    else document.startViewTransition(apply);
  }
}

export const view = new View();
