<script lang="ts">
  import { FolderOpen } from "lucide";
  import type { KnowledgeUsed } from "../../lib/api/types";
  import { i18n } from "../../lib/i18n/index.svelte";
  import Icon from "../ui/Icon.svelte";

  /** Which documents of the project a reply could read. */
  let { used }: { used: KnowledgeUsed } = $props();

  const t = $derived(i18n.t.projects);
</script>

{#if used.items.length}
  <details>
    <summary><Icon of={FolderOpen} size={14} />{t.sources(used.items.length)}</summary>
    <p>{used.mode === "whole" ? t.sourcesWhole : t.sourcesExtracts}</p>
    <ul>
      {#each used.items as item (item.id)}
        <li>{item.name ?? t.sourceGone}{used.mode === "extracts" ? `, ${t.extracts(item.extracts)}` : ""}</li>
      {/each}
    </ul>
  </details>
{:else}
  <p class="none"><Icon of={FolderOpen} size={14} />{t.sourcesNone}</p>
{/if}

<style>
  details,
  .none {
    margin-top: 8px;
    color: var(--ink-2);
    font-size: var(--text-s);
  }
  summary,
  .none {
    display: flex;
    align-items: center;
    gap: 6px;
    width: fit-content;
  }
  summary {
    min-height: 28px;
    text-decoration: underline;
    text-decoration-color: var(--edge);
    text-underline-offset: 3px;
    cursor: pointer;
  }
  ul {
    margin-top: 4px;
    padding-left: 20px;
    color: var(--ink);
    overflow-wrap: anywhere;
  }
</style>
