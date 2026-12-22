<script lang="ts">
  import type { Snippet } from "svelte";

  let { title, intro, children, action }: { title: string; intro?: string; children: Snippet; action?: Snippet } = $props();
</script>

<section>
  <header>
    <div>
      <h2>{title}</h2>
      {#if intro}<p>{intro}</p>{/if}
    </div>
    {#if action}{@render action()}{/if}
  </header>
  {@render children()}
</section>

<style>
  section {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 14px;
    min-width: 0;
  }
  header {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-end;
    justify-content: space-between;
    gap: 12px;
  }
  header > div {
    flex: 1 1 260px;
  }
  h2 {
    font-size: var(--text-l);
    font-weight: 620;
    line-height: 1.3;
  }
  p {
    max-width: 62ch;
    margin-top: 4px;
    color: var(--ink-2);
    text-wrap: pretty;
  }
</style>
