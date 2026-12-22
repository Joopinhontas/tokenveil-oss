<script lang="ts">
  import { parseMasked } from "../../lib/tokens/parse";
  import { plain } from "./plain";

  /**
   * A masked text, always shown veiled, whatever the current view. `values` gives the real
   * value of the tokens this page knows; the others open no card when clicked.
   */
  let { text, values }: { text: string; values?: ReadonlyMap<string, string> } = $props();

  const segments = $derived(
    parseMasked(text).map((part) =>
      part.kind === "text" ? part : { kind: "masked" as const, token: part.token, value: values?.get(part.token) ?? "" },
    ),
  );
</script>

<span data-view="veiled" use:plain={segments}></span>
