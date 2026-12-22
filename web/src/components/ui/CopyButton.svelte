<script lang="ts">
  import { Check, Copy } from "lucide";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { copyText } from "../../lib/util/browser";
  import { toasts } from "../../lib/state/toasts.svelte";
  import Icon from "./Icon.svelte";

  let { text, label, kind = "button" }: { text: string | (() => string); label?: string; kind?: "button" | "main" | "icon" } =
    $props();

  let copied = $state(false);
  const name = $derived(label ?? i18n.t.common.copy);

  async function copy() {
    if (!(await copyText(typeof text === "string" ? text : text()))) {
      toasts.show(i18n.t.errors.unknown, "error");
      return;
    }
    copied = true;
    setTimeout(() => (copied = false), 1600);
  }
</script>

<button
  type="button"
  class={kind === "icon" ? "icon-btn" : kind === "main" ? "btn btn-main" : "btn btn-small"}
  aria-label={kind === "icon" ? name : undefined}
  title={kind === "icon" ? name : undefined}
  onclick={copy}
>
  <Icon of={copied ? Check : Copy} size={16} />
  {#if kind !== "icon"}{copied ? i18n.t.common.copied : name}{/if}
</button>
<span class="sr-only" aria-live="polite">{copied ? i18n.t.common.copied : ""}</span>
