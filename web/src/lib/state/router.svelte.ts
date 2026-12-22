/** An address cut while it was copied must open something, not an empty window. */
function decode(part: string): string {
  try {
    return decodeURIComponent(part);
  } catch {
    return part;
  }
}

/** Hash routes: the server only has to serve one static page. */
class Router {
  #hash = $state(location.hash);

  constructor() {
    addEventListener("hashchange", () => (this.#hash = location.hash));
  }

  /** "#/settings/models" gives ["settings", "models"]. */
  get path(): string[] {
    return this.#hash.replace(/^#\/?/, "").split("/").filter(Boolean).map(decode);
  }

  go(hash: string, { replace = false } = {}): void {
    if (replace) {
      history.replaceState(null, "", hash);
      this.#hash = hash;
    } else {
      location.hash = hash;
    }
  }
}

export const router = new Router();
