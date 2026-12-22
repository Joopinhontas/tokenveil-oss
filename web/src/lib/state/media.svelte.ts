import { MediaQuery } from "svelte/reactivity";

const wide = new MediaQuery("min-width: 1280px");
const narrow = new MediaQuery("max-width: 900px");

/** Layout switches that need different components, not only different styles. */
export const media = {
  get wide(): boolean {
    return wide.current;
  },
  get narrow(): boolean {
    return narrow.current;
  },
};
