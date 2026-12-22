<script lang="ts">
  import { Download, FileText } from "lucide";
  import Counts from "../../components/Counts.svelte";
  import Veiled from "../../components/chat/Veiled.svelte";
  import Icon from "../../components/ui/Icon.svelte";
  import Notice from "../../components/ui/Notice.svelte";
  import type { MaskedFile } from "../../lib/api/types";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { extensionOf, fromBase64, saveBlob } from "../../lib/util/browser";
  import Dropped from "./Dropped.svelte";

  /** What was masked in a file, shown before its copy is taken. */
  let { file }: { file: MaskedFile & { name: string } } = $props();
  const t = $derived(i18n.t.share);
  const notes = $derived(file.notes.flatMap(({ note, pages }) => i18n.t.projects.notes[note]?.(pages ?? []) ?? []));
  let save = $state<HTMLButtonElement>();
  $effect(() => {
    void file;
    save?.focus({ preventScroll: true });
  });

  function download() {
    // Its own name may hold the name of somebody, and the AI reads it too.
    if (file.file !== null) saveBlob(fromBase64(file.file, file.mime ?? ""), `${t.copyName}.${extensionOf(file.name)}`);
  }
</script>

<div class="copy">
  <p class="title"><Icon of={FileText} size={17} /><span>{file.name}</span></p>
  {#if Object.keys(file.detected).length}<Counts counts={file.detected} />{:else}<Notice>{t.nothingInFile}</Notice>{/if}
  {#each notes as note (note)}<Notice>{note}</Notice>{/each}
  {#if file.file === null}
    <Notice>{t.textOnly}</Notice>
  {:else}
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <div class="sheet" tabindex="0" role="region" aria-label={t.preview}><Veiled text={file.anonymized} /></div>
    {#if file.cut}<p class="hint">{t.cut}</p>{/if}
    <Dropped parts={file.removed} />
    <button bind:this={save} class="btn btn-main" type="button" onclick={download}>
      <Icon of={Download} size={17} />{t.download}
    </button>
    <p class="hint">{t.notKept}</p>
  {/if}
</div>

<style>
  .copy {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 12px;
    justify-items: start;
    width: 100%;
  }
  .title {
    display: flex;
    align-items: center;
    gap: 8px;
    font-weight: 560;
    overflow-wrap: anywhere;
  }
  .sheet {
    width: 100%;
    max-height: 38vh;
    overflow: auto;
    padding: 14px 16px;
    border: 1px solid var(--veil-line);
    border-radius: var(--r-panel);
    background: var(--veiled);
    line-height: 1.75;
    overflow-wrap: anywhere;
    white-space: pre-wrap;
  }
</style>
