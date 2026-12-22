/**
 * Puts a fixed panel next to its button or its value, inside the window, and keeps it there while the page
 * scrolls. A value cut over two lines is held by the first one. Returns the cleanup.
 */
export function place(panel: HTMLElement, anchor: Element, gap = 6): () => void {
  const update = () => {
    // Written again by a reply that goes on: the panel stays where it is.
    if (!anchor.isConnected) return;
    const box = anchor.getClientRects()[0] ?? anchor.getBoundingClientRect();
    const { offsetWidth: width, offsetHeight: height } = panel;
    const below = box.bottom + gap;
    const fitsBelow = below + height <= innerHeight - 8;
    const top = fitsBelow || box.top - gap - height < 8 ? Math.min(below, innerHeight - height - 8) : box.top - gap - height;
    const wanted = box.left + width > innerWidth - 8 ? box.right - width : box.left;
    panel.style.top = `${Math.max(8, top)}px`;
    panel.style.left = `${Math.min(Math.max(8, wanted), Math.max(8, innerWidth - width - 8))}px`;
  };
  update();
  const onscroll = (event: Event) => !(event.target instanceof Node && panel.contains(event.target)) && update();
  addEventListener("resize", update);
  addEventListener("scroll", onscroll, { capture: true, passive: true });
  return () => {
    removeEventListener("resize", update);
    removeEventListener("scroll", onscroll, { capture: true });
  };
}
