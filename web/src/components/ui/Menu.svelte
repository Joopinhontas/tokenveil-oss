<script lang="ts" module>
  import type { IconNode } from "lucide";

  export interface MenuItem {
    label: string;
    icon?: IconNode;
    danger?: boolean;
    onselect: () => void;
  }
</script>

<script lang="ts">
  import { Ellipsis } from "lucide";
  import type { Snippet } from "svelte";
  import Icon from "./Icon.svelte";
  import { place } from "./place";

  let {
    items,
    label,
    trigger,
    triggerClass = "icon-btn",
  }: { items: MenuItem[]; label: string; trigger?: Snippet; triggerClass?: string } = $props();

  let open = $state(false);
  let button: HTMLButtonElement;
  let menu = $state<HTMLElement>();

  function show() {
    open = true;
  }

  function hide(refocus = true) {
    open = false;
    if (refocus) button.focus();
  }

  function onkeydown(event: KeyboardEvent) {
    const entries = [...(menu?.querySelectorAll("button") ?? [])];
    const index = entries.indexOf(document.activeElement as HTMLButtonElement);
    const target = {
      ArrowDown: entries[(index + 1) % entries.length],
      ArrowUp: entries[(index - 1 + entries.length) % entries.length],
      Home: entries[0],
      End: entries.at(-1),
    }[event.key];
    if (target) {
      event.preventDefault();
      target.focus();
    } else if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      hide();
    } else if (event.key === "Tab") {
      hide(false);
    }
  }

  $effect(() => {
    if (!open || !menu) return;
    menu.showPopover();
    const release = place(menu, button);
    // Once in place: the focus would otherwise scroll what is behind.
    menu.querySelector("button")?.focus({ preventScroll: true });
    return release;
  });
</script>

<svelte:window
  onpointerdown={(event) => {
    if (open && event.target instanceof Node && !menu?.contains(event.target) && !button.contains(event.target)) {
      hide(false);
    }
  }}
/>

<button
  bind:this={button}
  class={triggerClass}
  type="button"
  aria-label={label}
  aria-haspopup="menu"
  aria-expanded={open}
  onclick={() => (open ? hide() : show())}
>
  {#if trigger}{@render trigger()}{:else}<Icon of={Ellipsis} />{/if}
</button>

{#if open}
  <div bind:this={menu} class="menu" popover="manual" role="menu" tabindex="-1" aria-label={label} {onkeydown}>
    {#each items as item (item.label)}
      <button
        type="button"
        role="menuitem"
        class:danger={item.danger}
        onclick={() => {
          hide();
          item.onselect();
        }}
      >
        {#if item.icon}<Icon of={item.icon} size={16} />{/if}
        {item.label}
      </button>
    {/each}
  </div>
{/if}

<style>
  .menu {
    position: fixed;
    inset: auto;
    height: fit-content;
    max-height: calc(100dvh - 16px);
    overflow: auto;
    min-width: 200px;
    max-width: min(320px, calc(100vw - 16px));
    margin: 0;
    padding: 5px;
    border: 1px solid var(--line);
    border-radius: var(--r-panel);
    background: var(--raised);
    box-shadow: var(--float);
    color: var(--ink);
  }
  .menu button {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    min-height: var(--control);
    padding: 6px 10px;
    border-radius: 6px;
    text-align: left;
  }
  .menu button:hover,
  .menu button:focus-visible {
    background: var(--hover);
    outline: none;
  }
  .menu button:focus-visible {
    box-shadow: inset 0 0 0 1.5px var(--ink);
  }
  .menu .danger {
    color: var(--bare);
  }
</style>
