<script lang="ts" generics="T extends string">
  import { tick } from "svelte";
  import { i18n } from "../../lib/i18n/index.svelte";

  /** One choice among a few, each with its consequence in a sentence. */
  let {
    label,
    options,
    value,
    onchange,
    disabled = false,
    locked = false,
  }: {
    label: string;
    options: { value: T; label: string; help?: string }[];
    value: T;
    onchange: (value: T) => void;
    disabled?: boolean;
    locked?: boolean | undefined;
  } = $props();

  const name = $props.id();
  let group = $state<HTMLElement>();

  /** The browser ticks the circle by itself. What was refused must not stay ticked. */
  async function choose(wanted: T) {
    onchange(wanted);
    await tick();
    for (const input of group?.querySelectorAll("input") ?? []) input.checked = input.value === value;
  }
</script>

<div bind:this={group} role="radiogroup" aria-label={label}>
  {#each options as option (option.value)}
    <label class:on={option.value === value} class:locked>
      <input
        type="radio"
        {name}
        value={option.value}
        checked={option.value === value}
        disabled={disabled || locked}
        onchange={() => void choose(option.value)}
      />
      <span>
        <b>{option.label}</b>
        {#if option.help}<span class="hint">{option.help}</span>{/if}
      </span>
    </label>
  {/each}
  {#if locked}<p class="hint">{i18n.t.common.lockedHelp}</p>{/if}
</div>

<style>
  div {
    display: grid;
    gap: 8px;
  }
  label {
    display: flex;
    gap: 12px;
    padding: 13px 14px;
    border: 1px solid var(--line);
    border-radius: var(--r-panel);
    cursor: pointer;
  }
  label:hover:not(.locked) {
    background: var(--sunk);
  }
  .locked {
    cursor: default;
  }
  .on {
    border-color: var(--ink);
    box-shadow: inset 0 0 0 0.5px var(--ink);
  }
  input {
    flex: none;
    width: 17px;
    height: 17px;
    margin: 1.5px 0 0;
  }
  b {
    display: block;
    font-weight: 580;
  }
  .hint {
    text-wrap: pretty;
  }
</style>
