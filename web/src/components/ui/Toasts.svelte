<script lang="ts">
  import { Check, TriangleAlert, X } from "lucide";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { toasts } from "../../lib/state/toasts.svelte";
  import Icon from "./Icon.svelte";

  let layer: HTMLElement;
  // Shown again each time: what opened last is on top, and an open dialog would cover the rest.
  $effect(() => {
    if (!toasts.list.length) return;
    if (layer.matches(":popover-open")) layer.hidePopover();
    layer.showPopover();
  });
</script>

<div bind:this={layer} class="toasts" popover="manual" role="status" aria-live="polite">
  {#each toasts.list as toast (toast.id)}
    <div class="toast" class:error={toast.kind === "error"}>
      <Icon of={toast.kind === "error" ? TriangleAlert : Check} size={16} />
      <span>{toast.text}</span>
      <button type="button" aria-label={i18n.t.common.close} onclick={() => toasts.close(toast.id)}>
        <Icon of={X} size={15} />
      </button>
    </div>
  {/each}
</div>

<style>
  .toasts {
    position: fixed;
    z-index: 50;
    inset: calc(14px + env(safe-area-inset-top)) auto auto 50%;
    margin: 0;
    padding: 0;
    border: 0;
    background: none;
    overflow: visible;
    display: grid;
    gap: 8px;
    justify-items: center;
    width: min(440px, calc(100vw - 24px));
    transform: translateX(-50%);
    pointer-events: none;
  }
  .toast {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    max-width: 100%;
    padding: 10px 10px 10px 14px;
    border-radius: var(--r-panel);
    background: var(--ink);
    box-shadow: var(--float);
    color: var(--on-ink);
    pointer-events: auto;
    animation: drop 180ms var(--ease);
  }
  .toast :global(svg) {
    margin-top: 2px;
  }
  .error {
    border: 1px solid var(--bare);
    background: var(--bare-soft);
    color: var(--ink);
  }
  button {
    position: relative;
    margin-left: 4px;
    opacity: 0.75;
  }
  button::after {
    content: "";
    position: absolute;
    inset: -10px;
  }
  @keyframes drop {
    from {
      transform: translateY(-8px);
      opacity: 0;
    }
  }
</style>
