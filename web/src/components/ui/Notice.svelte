<script lang="ts">
  import { Check, Info, TriangleAlert } from "lucide";
  import type { Snippet } from "svelte";
  import Icon from "./Icon.svelte";

  let {
    kind = "info",
    title,
    children,
    action,
  }: { kind?: "info" | "error" | "success"; title?: string; children?: Snippet; action?: Snippet } = $props();

  const icons = { info: Info, error: TriangleAlert, success: Check };
</script>

<div class="notice {kind}" role={kind === "error" ? "alert" : "status"}>
  <span class="icon"><Icon of={icons[kind]} size={17} /></span>
  <div class="text">
    {#if title}<strong>{title}</strong>{/if}
    {#if children}<div>{@render children()}</div>{/if}
  </div>
  {#if action}<div class="action">{@render action()}</div>{/if}
</div>

<style>
  .notice {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-start;
    gap: 10px;
    padding: 11px 14px;
    border: 1px solid var(--line);
    border-radius: var(--r-panel);
    background: var(--sunk);
    text-wrap: pretty;
  }
  .error {
    border-color: var(--bare-line);
    background: var(--bare-soft);
  }
  .error .icon,
  .error strong {
    color: var(--bare);
  }
  .icon {
    padding-top: 1.5px;
  }
  .text {
    flex: 1 1 220px;
    min-width: 0;
  }
  strong {
    font-weight: 640;
  }
  .action {
    margin: -3px -4px -3px 0;
  }
</style>
