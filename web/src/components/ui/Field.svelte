<script lang="ts">
  import { Lock } from "lucide";
  import type { Snippet } from "svelte";
  import { i18n } from "../../lib/i18n/index.svelte";
  import Icon from "./Icon.svelte";

  /** Label, control, help, error. The control receives the ids to connect them. */
  let {
    label,
    help,
    error,
    optional = false,
    locked = false,
    children,
  }: {
    label: string;
    help?: string;
    error?: string;
    optional?: boolean;
    locked?: boolean;
    children: Snippet<[{ id: string; "aria-describedby": string | undefined; "aria-invalid": true | undefined; readonly: boolean }]>;
  } = $props();

  const id = $props.id();
  const note = $derived(locked ? i18n.t.common.lockedHelp : (error ?? help));
</script>

<div class="field">
  <div class="top">
    <label for={id}>{label}</label>
    {#if optional}<span class="hint">{i18n.t.common.optional}</span>{/if}
    {#if locked}<span class="tag"><Icon of={Lock} size={12} />{i18n.t.common.locked}</span>{/if}
  </div>
  {@render children({
    id,
    "aria-describedby": note ? `${id}-note` : undefined,
    "aria-invalid": error ? true : undefined,
    readonly: locked,
  })}
  {#if note}<p id="{id}-note" class="note" class:error={error && !locked}>{note}</p>{/if}
</div>

<style>
  .field {
    display: grid;
    gap: 6px;
    min-width: 0;
  }
  .top {
    display: flex;
    align-items: baseline;
    gap: 8px;
  }
  label {
    font-weight: 580;
  }
  .note {
    color: var(--ink-3);
    font-size: var(--text-s);
    text-wrap: pretty;
  }
  .error {
    color: var(--bare);
  }
</style>
