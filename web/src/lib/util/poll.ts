/** Runs `action` now and then while the page is looked at, and as soon as it is looked at again. */
export function whileVisible(action: () => void, every = 30_000): () => void {
  const run = () => {
    if (!document.hidden) action();
  };
  const timer = setInterval(run, every);
  document.addEventListener("visibilitychange", run);
  return () => {
    clearInterval(timer);
    document.removeEventListener("visibilitychange", run);
  };
}
