<script lang="ts">
  import { Download, FileText } from "lucide";
  import type { ToolStep } from "../../lib/api/types";
  import { i18n } from "../../lib/i18n/index.svelte";
  import type { Program } from "../../lib/state/programs.svelte";
  import { saveBlob } from "../../lib/util/browser";
  import Icon from "../ui/Icon.svelte";

  /** The files that a program made. Only the page that ran it has them. */
  let { files, program }: { files: ToolStep["files"]; program: Program | undefined } = $props();

  const t = $derived(i18n.t.tools);
  const made = $derived(program?.made ?? []);
</script>

<div class="files">
  {#each files as file, index (index)}
    {@const kept = made[index]}
    {#if kept}
      <button class="btn btn-small" type="button" onclick={() => saveBlob(new Blob([kept.bytes]), kept.name)}>
        <Icon of={Download} size={14} /><span class="truncate">{t.download(kept.name)}</span>
      </button>
    {:else}
      <span class="gone"><Icon of={FileText} size={14} /><span class="truncate">{file.name}</span></span>
    {/if}
  {/each}
</div>
{#if !made.length}<p class="hint">{t.filesGone}</p>{/if}

<style>
  .files {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-top: 6px;
  }
  .btn,
  .gone {
    max-width: 100%;
  }
  .gone {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    color: var(--ink-2);
    font-size: var(--text-s);
  }
</style>
