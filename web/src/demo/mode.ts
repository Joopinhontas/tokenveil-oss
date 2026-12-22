const KEY = "demonstration";

/** The parts of the demonstration. Null in a normal build, which does not contain them. */
export const demo = __DEMO__
  ? {
      server: () => import("./server"),
      banner: () => import("./Banner.svelte"),
      page: () => import("../pages/demo/DemoPage.svelte"),
    }
  : null;

/** It lasts for the tab, until it is left. */
export const demoOn = demo !== null && (location.hash.startsWith("#/demo") || sessionStorage.getItem(KEY) === "1");
if (demoOn) sessionStorage.setItem(KEY, "1");

export function leaveDemo(): void {
  sessionStorage.removeItem(KEY);
  location.hash = "#/";
  location.reload();
}
