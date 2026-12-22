<script lang="ts">
  import type { Snippet } from "svelte";

  /** Second level of navigation: a column on a wide screen, a scrolling row on a phone. */
  let {
    title,
    items,
    current,
    waiting = false,
    children,
  }: {
    title: string;
    items: { href: string; id: string; label: string }[];
    current: string;
    /** More entries may come: nothing is shown that would move under the pointer. */
    waiting?: boolean;
    children: Snippet;
  } = $props();

  let row: HTMLElement;
  $effect(() => {
    void [current, items.length];
    row.querySelector("[aria-current]")?.scrollIntoView({ block: "nearest", inline: "center" });
  });
</script>

<div class="layout">
  <nav aria-label={title} bind:this={row}>
    <p>{title}</p>
    {#each items as item (item.id)}
      <a href={item.href} class:waiting aria-current={item.id === current ? "page" : undefined}>{item.label}</a>
    {/each}
  </nav>
  <!-- A long table holds nothing to focus: the arrow keys must still scroll it. -->
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <div class="content" role="region" aria-label={items.find((item) => item.id === current)?.label ?? title} tabindex="0">{@render children()}</div>
</div>

<style>
  .layout {
    display: grid;
    grid-template-columns: 212px minmax(0, 1fr);
    height: 100%;
  }
  nav {
    display: flex;
    flex-direction: column;
    gap: 1px;
    padding: 40px 12px 24px;
    overflow-y: auto;
    border-right: 1px solid var(--line);
  }
  p {
    padding: 0 10px 12px;
    font-size: var(--text-l);
    font-weight: 620;
    line-height: 1.5;
  }
  .waiting {
    visibility: hidden;
  }
  a {
    display: flex;
    align-items: center;
    min-height: var(--control);
    padding: 4px 10px;
    border-radius: var(--r-field);
    color: var(--ink-2);
    font-weight: 540;
    text-decoration: none;
  }
  a:hover {
    background: var(--hover);
    color: var(--ink);
  }
  a[aria-current] {
    background: var(--press);
    color: var(--ink);
    font-weight: 620;
  }
  .content {
    position: relative;
    overflow-y: auto;
    outline-offset: -2px;
  }
  /* Same left edge on every page of a section, whatever its width. */
  .content > :global(.page) {
    margin: 0;
    padding-left: 48px;
  }
  @media (max-width: 900px) {
    .layout {
      grid-template-columns: minmax(0, 1fr);
      grid-template-rows: auto minmax(0, 1fr);
    }
    nav {
      flex-direction: row;
      gap: 4px;
      padding: 60px 12px 8px;
      overflow-x: auto;
      border-right: 0;
      border-bottom: 1px solid var(--line);
      scrollbar-width: none;
    }
    a {
      flex: none;
      padding: 0 12px;
    }
    .content > :global(.page) {
      margin: 0 auto;
      padding-top: 20px;
      padding-left: 24px;
    }
    .content > :global(.page)::before {
      content: none;
    }
    p {
      position: absolute;
      top: 14px;
      left: 46px;
    }
  }
  @media (max-width: 760px) {
    .content > :global(.page) {
      padding-left: 16px;
    }
  }
</style>
