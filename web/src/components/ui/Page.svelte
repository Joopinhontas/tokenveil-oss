<script lang="ts">
  import type { Snippet } from "svelte";

  /** One column for every page that is not a conversation. */
  let {
    title,
    intro,
    wide = false,
    children,
    action,
  }: { title: string; intro?: string | undefined; wide?: boolean; children: Snippet; action?: Snippet } = $props();
</script>

<section class="page" class:wide>
  <header>
    <div>
      <h1>{title}</h1>
      {#if intro}<p>{intro}</p>{/if}
    </div>
    {#if action}{@render action()}{/if}
  </header>
  {@render children()}
</section>

<style>
  .page {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 28px;
    align-content: start;
    width: 100%;
    max-width: 688px;
    margin: 0 auto;
    padding: 40px 24px 72px;
  }
  .wide {
    max-width: 928px;
  }
  header {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-start;
    justify-content: space-between;
    gap: 16px;
  }
  header > div {
    flex: 1 1 300px;
    min-width: 0;
  }
  h1 {
    font-size: var(--text-xl);
    font-stretch: 118%;
    font-weight: 640;
    letter-spacing: -0.015em;
    line-height: 1.2;
  }
  p {
    max-width: 60ch;
    margin-top: 8px;
    color: var(--ink-2);
    text-wrap: pretty;
  }
  /* A strip under the menu button, for the text not to pass behind it. SubNav has its own row. */
  @media (max-width: 900px) {
    .page {
      padding-top: 0;
    }
    .page::before {
      content: "";
      position: sticky;
      z-index: 2;
      top: 0;
      height: 56px;
      margin: 0 -24px -24px;
      background: var(--sheet);
    }
    .page :global(:is(a, button, input, select, textarea, summary)) {
      scroll-margin-top: 64px;
    }
  }
  @media (max-width: 760px) {
    .page {
      gap: 24px;
      padding-inline: 16px;
      padding-bottom: 48px;
    }
    .page::before {
      margin: 0 -16px -20px;
    }
  }
</style>
