<script lang="ts">
  import { Menu as MenuIcon } from "lucide";
  import type { Snippet } from "svelte";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { media } from "../../lib/state/media.svelte";
  import { router } from "../../lib/state/router.svelte";
  import Icon from "../ui/Icon.svelte";
  import Palette from "./Palette.svelte";
  import Sidebar from "./Sidebar.svelte";

  let { children }: { children: Snippet } = $props();

  let palette = $state(false);
  let drawer = $state<HTMLDialogElement>();

  $effect(() => {
    void router.path;
    drawer?.close();
    palette = false;
  });

  function search() {
    drawer?.close();
    palette = true;
  }
</script>

<svelte:window
  onkeydown={(event) => {
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "k") {
      event.preventDefault();
      palette = !palette;
    }
  }}
  ondragover={(event) => {
    // A file dropped beside the place made for it would open instead of the application.
    if (event.defaultPrevented || !event.dataTransfer?.types.includes("Files")) return;
    event.preventDefault();
    event.dataTransfer.dropEffect = "none";
  }}
/>

<a class="skip" href="#main" onclick={(event) => {
  event.preventDefault();
  document.getElementById("main")?.focus();
}}>{i18n.t.common.skip}</a>

<div class="shell">
  {#if media.narrow}
    <button class="icon-btn burger" type="button" aria-label={i18n.t.nav.open} onclick={() => drawer?.showModal()}>
      <Icon of={MenuIcon} size={20} />
    </button>
    <dialog bind:this={drawer} aria-label={i18n.t.nav.label} onclick={(event) => event.target === drawer && drawer?.close()}>
      <Sidebar onsearch={search} onclose={() => drawer?.close()} />
    </dialog>
  {:else}
    <div class="side"><Sidebar onsearch={search} /></div>
  {/if}
  <main id="main" tabindex="-1">{@render children()}</main>
</div>

{#if palette}<Palette onclose={() => (palette = false)} />{/if}

<style>
  .shell {
    position: relative;
    display: flex;
    height: 100%;
  }
  .side {
    flex: none;
    width: 264px;
  }
  main {
    position: relative;
    flex: 1;
    min-width: 0;
    margin: 8px 8px 8px 0;
    overflow: hidden;
    /* Nothing may scroll the sheet itself, not even the focus. */
    overflow: clip;
    border: 1px solid var(--line);
    border-radius: var(--r-sheet);
    background: var(--sheet);
    outline: none;
    view-transition-name: sheet;
  }
  /* The page fills the sheet. What floats above it keeps its own height. */
  main > :global(:not([popover], dialog, .sr-only)) {
    position: relative;
    height: 100%;
    overflow-y: auto;
  }
  .burger {
    position: absolute;
    z-index: 5;
    top: calc(6px + env(safe-area-inset-top));
    left: 6px;
    width: 44px;
    height: 44px;
  }
  dialog {
    width: min(300px, 86vw);
    max-width: none;
    height: 100dvh;
    max-height: none;
    margin: 0;
    padding: 0;
    border: 0;
    background: var(--ground);
    box-shadow: var(--float);
    color: var(--ink);
  }
  dialog[open] {
    animation: in 200ms var(--ease);
  }
  dialog::backdrop {
    background: var(--shade);
  }
  .skip {
    position: fixed;
    z-index: 60;
    top: 10px;
    left: 10px;
    padding: 10px 14px;
    border-radius: var(--r-field);
    background: var(--ink);
    color: var(--on-ink);
    transform: translateY(-80px);
  }
  .skip:focus {
    transform: none;
  }
  @keyframes in {
    from {
      transform: translateX(-100%);
    }
  }
  @media (max-width: 900px) {
    main {
      margin: 0;
      border: 0;
      border-radius: 0;
      padding-top: env(safe-area-inset-top);
    }
  }
</style>
