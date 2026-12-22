/** Keeps a conversation at its end while a reply grows, unless the person scrolled up. */
export class Follower {
  atEnd = true;
  readonly #observer: ResizeObserver;
  #top = 0;

  constructor(
    readonly scroller: HTMLElement,
    content: (HTMLElement | undefined)[],
    readonly onchange: (atEnd: boolean) => void,
  ) {
    this.#observer = new ResizeObserver(() => this.atEnd && this.toEnd());
    for (const element of [scroller, ...content]) if (element) this.#observer.observe(element);
    scroller.addEventListener("scroll", this.#onscroll, { passive: true });
  }

  #onscroll = () => {
    const { scrollHeight, scrollTop, clientHeight } = this.scroller;
    const up = scrollTop < this.#top;
    this.#top = scrollTop;
    // A reply that grew since the last move is not somebody who scrolls up.
    if (this.atEnd && !up) return;
    const atEnd = scrollHeight - scrollTop - clientHeight < 48;
    if (atEnd === this.atEnd) return;
    this.atEnd = atEnd;
    this.onchange(atEnd);
  };

  toEnd(smooth = false): void {
    const moves = smooth && !matchMedia("(prefers-reduced-motion: reduce)").matches;
    this.scroller.scrollTo({ top: this.scroller.scrollHeight, behavior: moves ? "smooth" : "instant" });
  }

  /** Remembers which message is being read. The returned function puts it back in place. */
  anchor(): () => void {
    const top = this.scroller.getBoundingClientRect().top;
    const row = [...this.scroller.querySelectorAll("article")].find((item) => item.getBoundingClientRect().bottom > top + 8);
    if (!row || this.atEnd) return () => this.atEnd && this.toEnd();
    const before = row.getBoundingClientRect().top;
    return () => this.scroller.scrollBy(0, row.getBoundingClientRect().top - before);
  }

  destroy(): void {
    this.#observer.disconnect();
    this.scroller.removeEventListener("scroll", this.#onscroll);
  }
}
