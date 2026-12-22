<script lang="ts">
  import { i18n } from "../../lib/i18n/index.svelte";
  import type { ToolStep } from "../../lib/api/types";

  /** The pages found for a reply. Nothing is loaded from them until somebody follows a link. */
  let { steps }: { steps: readonly ToolStep[] } = $props();

  const t = $derived(i18n.t.tools);
  /** The server only keeps web addresses. This is the last check before a link. */
  function site(url: string): string | null {
    const address = URL.canParse(url) ? new URL(url) : null;
    return address && ["http:", "https:"].includes(address.protocol) ? address.hostname : null;
  }
  const sources = $derived([
    ...new Map(
      steps
        .flatMap((step) => step.sources)
        .flatMap(({ title, url }) => {
          const host = site(url);
          return host ? [[url, { title: title || host, url, host }] as const] : [];
        }),
    ).values(),
  ]);
</script>

{#if sources.length}
  <div class="sources">
    <p>{t.sources}</p>
    <ol>
      {#each sources as source (source.url)}
        <li>
          <a href={source.url} target="_blank" rel="noopener noreferrer nofollow" title={source.url}>{source.title}</a>
          <span>{source.host}</span>
        </li>
      {/each}
    </ol>
  </div>
{/if}

<style>
  .sources {
    margin-top: 12px;
    padding-top: 10px;
    border-top: 1px solid var(--line);
    color: var(--ink-2);
    font-size: var(--text-s);
  }
  p {
    font-weight: 600;
  }
  ol {
    display: grid;
    gap: 4px;
    margin-top: 4px;
    padding-left: 20px;
  }
  li {
    overflow-wrap: anywhere;
  }
  a {
    color: var(--ink);
    text-underline-offset: 3px;
  }
  span {
    margin-left: 4px;
  }
</style>
