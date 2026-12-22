<script lang="ts">
  import { Check } from "lucide";
  import Icon from "./Icon.svelte";

  /** On is told by the position, the tick and the fill: never by the colour alone. */
  let {
    checked,
    onchange,
    label,
    help,
    disabled = false,
  }: { checked: boolean; onchange: (checked: boolean) => void; label: string; help?: string | undefined; disabled?: boolean } =
    $props();

  const id = $props.id();
</script>

<div class="switch">
  <div class="text">
    <label for={id}>{label}</label>
    {#if help}<p class="hint" id="{id}-help">{help}</p>{/if}
  </div>
  <button
    {id}
    type="button"
    role="switch"
    aria-checked={checked}
    aria-label={label}
    aria-describedby={help ? `${id}-help` : undefined}
    {disabled}
    onclick={() => onchange(!checked)}
  >
    <span class="knob">{#if checked}<Icon of={Check} size={12} />{/if}</span>
  </button>
</div>

<style>
  .switch {
    display: flex;
    align-items: center;
    gap: 16px;
    width: 100%;
  }
  .text {
    flex: 1;
    min-width: 0;
  }
  label {
    font-weight: 560;
    cursor: pointer;
  }
  .hint {
    margin-top: 2px;
    text-wrap: pretty;
  }
  button {
    position: relative;
    flex: none;
    width: 42px;
    height: 24px;
    border: 1.5px solid var(--edge);
    border-radius: 12px;
    background: transparent;
    transition: background-color var(--fast);
  }
  /* Comfortable target without a bigger drawing. */
  button::after {
    content: "";
    position: absolute;
    inset: -10px -6px;
  }
  .knob {
    position: absolute;
    top: 2.5px;
    left: 3px;
    display: grid;
    place-items: center;
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: var(--edge);
    transition: transform var(--fast) var(--ease);
  }
  button[aria-checked="true"] {
    border-color: var(--ink);
    background: var(--ink);
  }
  button[aria-checked="true"] .knob {
    transform: translateX(17px);
    background: var(--sheet);
    color: var(--ink);
  }
  button:disabled {
    opacity: 0.55;
  }
</style>
