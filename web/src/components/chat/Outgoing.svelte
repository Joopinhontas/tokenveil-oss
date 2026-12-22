<script lang="ts">
  import { i18n } from "../../lib/i18n/index.svelte";
  import type { Segment } from "../../lib/tokens/align";
  import Veiled from "./Veiled.svelte";

  /** What the AI will receive, before it leaves. `segments` pairs each token with what was typed. */
  let { masked, segments = [] }: { masked: string; segments?: readonly Segment[] } = $props();

  const values = $derived(
    new Map(
      segments.flatMap((part) => (part.kind === "masked" && part.value ? [[part.token, part.value] as const] : [])),
    ),
  );

  const t = $derived(i18n.t.composer);
  let open = $state(false);
  let body = $state<HTMLElement>();
  let clipped = $state(false);

  $effect(() => {
    void masked;
    if (body && !open) clipped = body.scrollHeight > body.clientHeight + 2;
  });
</script>

<div class="outgoing">
  <div class="head">
    <span>{t.willReceive}</span>
    {#if clipped || open}
      <button type="button" aria-expanded={open} onclick={() => (open = !open)}>{open ? t.collapse : t.expand}</button>
    {/if}
  </div>
  <!-- Opened, a long text scrolls: the keyboard must reach it too. -->
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <div
    bind:this={body}
    class="text"
    class:open
    tabindex={open ? 0 : undefined}
    role={open ? "region" : undefined}
    aria-label={open ? t.willReceive : undefined}><Veiled text={masked} {values} /></div>
</div>

<style>
  .outgoing {
    margin: 4px 8px 0;
    padding: 9px 12px 10px;
    border: 1px solid var(--veil-line);
    border-radius: var(--r-field);
    background: var(--veiled);
    animation: open 160ms var(--ease);
  }
  .head {
    display: flex;
    justify-content: space-between;
    margin-bottom: 2px;
    color: var(--veil);
    font-size: var(--text-s);
    font-weight: 600;
  }
  button {
    position: relative;
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  button::after {
    content: "";
    position: absolute;
    inset: -8px;
  }
  .text {
    display: -webkit-box;
    max-height: 5.1em;
    overflow: hidden;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    line-height: 1.7;
    overflow-wrap: anywhere;
    white-space: pre-wrap;
  }
  .open {
    display: block;
    max-height: 34vh;
    overflow: auto;
  }
  @keyframes open {
    from {
      transform: translateY(5px);
      opacity: 0;
    }
  }
</style>
