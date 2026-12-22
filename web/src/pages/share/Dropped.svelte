<script lang="ts">
  import { i18n } from "../../lib/i18n/index.svelte";

  /** What the copy of a file has no more, because nobody could check what it held. */
  let { parts }: { parts: string[] } = $props();
  const t = $derived(i18n.t.share);
  const names = $derived(parts.map((part) => t.parts[part] ?? t.parts.other!));
</script>

{#if names.length}
  <details>
    <summary>{t.dropped(names.length)}</summary>
    <ul>
      {#each names as name (name)}<li>{name}</li>{/each}
    </ul>
  </details>
{/if}

<style>
  summary {
    width: fit-content;
    padding: 4px 0;
    font-weight: 560;
    cursor: pointer;
  }
  ul {
    display: grid;
    gap: 4px;
    padding-left: 20px;
    list-style: disc;
  }
</style>
