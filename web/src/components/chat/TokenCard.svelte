<script lang="ts">
  import { i18n } from "../../lib/i18n/index.svelte";
  import { familyOf } from "../../lib/tokens/families";
  import { tokenType } from "../../lib/tokens/parse";
  import CopyButton from "../ui/CopyButton.svelte";
  import { place } from "../ui/place";
  import Veiled from "./Veiled.svelte";

  /** Opens next to a masked value that was clicked. */
  let {
    token,
    value,
    anchor,
    onclose,
  }: { token: string; value: string | null; anchor: Element; onclose: () => void } = $props();

  let card: HTMLElement;
  const t = $derived(i18n.t.token);
  const type = $derived(tokenType(token));

  $effect(() => {
    card.showPopover();
    const release = place(card, anchor);
    card.focus({ preventScroll: true });
    return release;
  });
</script>

<svelte:window
  onpointerdown={(event) => event.target instanceof Node && !card.contains(event.target) && onclose()}
  onkeydown={(event) => event.key === "Escape" && onclose()}
/>

<div bind:this={card} class="card" popover="manual" role="dialog" tabindex="-1" aria-label={i18n.type(type)}>
  <p class="kind">{i18n.type(type)} · {i18n.t.families[familyOf(type)]}</p>
  {#if value === null}
    <p class="lost">{t.lost}</p>
  {:else}
    <dl>
      <dt>{t.real}</dt>
      <dd class="value">{value}</dd>
      <dt>{t.sentAs}</dt>
      <dd><Veiled text={token} /></dd>
    </dl>
    <div class="row">
      <CopyButton text={value} label={t.copyValue} />
      <CopyButton text={token} label={t.copyToken} />
    </div>
  {/if}
</div>

<style>
  .card {
    position: fixed;
    inset: auto;
    height: fit-content;
    max-height: calc(100dvh - 16px);
    overflow: auto;
    width: min(328px, calc(100vw - 16px));
    margin: 0;
    padding: 14px;
    border: 1px solid var(--line);
    border-radius: var(--r-panel);
    background: var(--raised);
    box-shadow: var(--float);
    color: var(--ink);
  }
  .card:focus-visible {
    outline: none;
  }
  .kind {
    font-weight: 620;
  }
  .kind::first-letter {
    text-transform: uppercase;
  }
  .lost {
    margin-top: 8px;
    color: var(--ink-2);
  }
  dl {
    display: grid;
    gap: 2px;
    margin: 10px 0 14px;
  }
  dt {
    color: var(--ink-3);
    font-size: var(--text-s);
  }
  dd + dt {
    margin-top: 8px;
  }
  .value {
    max-height: 120px;
    overflow: auto;
    overflow-wrap: anywhere;
    white-space: pre-wrap;
  }
</style>
