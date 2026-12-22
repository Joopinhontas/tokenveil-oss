<script lang="ts">
  import { X } from "lucide";
  import type { Snippet } from "svelte";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { toasts } from "../../lib/state/toasts.svelte";
  import Icon from "./Icon.svelte";

  const FIRST = "input:not([type=radio], [type=checkbox], [type=file], [readonly]), textarea:not([readonly])";

  let {
    title,
    onclose,
    children,
    width = 460,
    bare = false,
    firm = false,
  }: {
    title: string;
    onclose: () => void;
    children: Snippet;
    width?: 460 | 620;
    bare?: boolean;
    /** It shows what cannot be shown again: a press outside does not close it. */
    firm?: boolean;
  } = $props();

  let dialog: HTMLDialogElement;
  /** A text selected with the mouse often ends outside: only a press that also began there closes. */
  let pressedOutside = false;
  /** The last field written in. What it holds must not go with a press outside, except a search. */
  let written: HTMLInputElement | HTMLTextAreaElement | null = null;

  function closeFromOutside() {
    if (firm || (!bare && written?.isConnected && written.value)) return;
    onclose();
  }

  /** The browser gives a press on a message above to the dialog below: it closes the message, not the dialog. */
  function onMessage({ clientX: x, clientY: y }: PointerEvent): boolean {
    const hit = [...document.querySelectorAll(".toast")].some((toast) => {
      const { left, right, top, bottom } = toast.getBoundingClientRect();
      return x >= left && x <= right && y >= top && y <= bottom;
    });
    if (hit) toasts.list = [];
    return hit;
  }

  $effect(() => {
    const opener = document.activeElement;
    dialog.showModal();
    // What the dialog is for comes first, not the button that closes it.
    // Not on a touch screen, where a keyboard would cover it.
    // A form that has to be read from the server comes a little later.
    const watch = new MutationObserver(focusFirst);
    function focusFirst() {
      if (!document.activeElement?.closest("header")) return watch.disconnect();
      dialog.querySelector<HTMLElement>(FIRST)?.focus({ preventScroll: true });
    }
    if (matchMedia("(pointer: fine)").matches) {
      watch.observe(dialog, { childList: true, subtree: true });
      focusFirst();
    }
    return () => {
      watch.disconnect();
      dialog.close();
      if (opener instanceof HTMLElement) opener.focus();
    };
  });
</script>

<!-- The backdrop belongs to the dialog: a click on the element itself is a click outside of its content. -->
<dialog
  bind:this={dialog}
  class:wide={width === 620}
  class:high={bare}
  aria-label={title}
  oncancel={(event) => {
    event.preventDefault();
    onclose();
  }}
  onpointerdown={(event) => (pressedOutside = event.target === dialog && !onMessage(event))}
  onclick={(event) => event.target === dialog && pressedOutside && closeFromOutside()}
  oninput={({ target }) => (written = target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement ? target : written)}
>
  <div class="inner" class:bare>
    {#if !bare}
      <header>
        <h2>{title}</h2>
        <button class="icon-btn" type="button" aria-label={i18n.t.common.close} onclick={onclose}><Icon of={X} /></button>
      </header>
    {/if}
    {@render children()}
  </div>
  <!-- A screen reader hears nothing from outside of an open dialog. -->
  <p class="sr-only" role="status">{toasts.list.at(-1)?.text}</p>
</dialog>

<style>
  dialog {
    width: min(460px, calc(100vw - 24px));
    height: fit-content;
    max-height: calc(100dvh - 24px);
    padding: 0;
    border: 1px solid var(--line);
    border-radius: var(--r-sheet);
    background: var(--sheet);
    box-shadow: var(--float);
    color: var(--ink);
    overflow: auto;
  }
  dialog[open] {
    animation: rise 180ms var(--ease);
  }
  dialog::backdrop {
    background: var(--shade);
  }
  .wide {
    width: min(620px, calc(100vw - 24px));
  }
  /* Above the keyboard of a phone. */
  @media (max-width: 900px) {
    .high {
      margin-top: calc(12px + env(safe-area-inset-top));
    }
  }
  .inner:not(.bare) {
    display: grid;
    gap: 16px;
    padding: 20px;
  }
  header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
  }
  h2 {
    padding-top: 5px;
    font-size: var(--text-l);
    font-weight: 620;
    line-height: 1.3;
  }
  header .icon-btn {
    margin: -4px -6px 0 0;
  }
  @keyframes rise {
    from {
      transform: translateY(8px);
      opacity: 0;
    }
  }
</style>
