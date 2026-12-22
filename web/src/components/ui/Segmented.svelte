<script lang="ts" generics="T extends string">
  import type { IconNode } from "lucide";
  import Icon from "./Icon.svelte";

  let {
    options,
    value,
    onchange,
    label,
  }: {
    options: { value: T; label: string; icon?: IconNode }[];
    value: T;
    onchange: (value: T) => void;
    label: string;
  } = $props();

  const name = $props.id();
</script>

<div class="segmented" role="radiogroup" aria-label={label}>
  {#each options as option (option.value)}
    <label class:on={option.value === value}>
      <input
        class="sr-only"
        type="radio"
        {name}
        value={option.value}
        checked={option.value === value}
        onchange={() => onchange(option.value)}
      />
      {#if option.icon}<Icon of={option.icon} size={15} />{/if}
      {option.label}
    </label>
  {/each}
</div>

<style>
  .segmented {
    display: inline-flex;
    max-width: 100%;
    padding: 3px;
    border-radius: var(--r-field);
    background: var(--hover);
  }
  label {
    position: relative;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    min-height: calc(var(--control) - 6px);
    padding: 0 12px;
    border-radius: 6px;
    color: var(--ink-2);
    font-weight: 540;
    cursor: pointer;
  }
  label:hover {
    color: var(--ink);
  }
  .on {
    background: var(--raised);
    box-shadow: 0 0 0 1px var(--edge);
    color: var(--ink);
  }
  label:has(:focus-visible) {
    outline: 2px solid var(--ink);
    outline-offset: 2px;
  }
</style>
