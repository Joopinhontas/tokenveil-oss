/**
 * What is being written holds real values, so it only lives in the memory of the page. The browser asks
 * before it closes or loads the page again.
 */
const held = new Set<() => boolean>();
let leaving = false;

/** Says whether something would be lost. */
export function hold(check: () => boolean): void {
  held.add(check);
}

/** The person signs out: nothing to ask. */
export function leave(): void {
  leaving = true;
}

export function onbeforeunload(event: BeforeUnloadEvent): void {
  if (!leaving && [...held].some((check) => check())) event.preventDefault();
}
