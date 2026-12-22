<script lang="ts">
  import { Download } from "lucide";
  import Icon from "../../components/ui/Icon.svelte";
  import Notice from "../../components/ui/Notice.svelte";
  import type { RestoredFile } from "../../lib/api/types";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { fromBase64, saveBlob } from "../../lib/util/browser";
  import Dropped from "./Dropped.svelte";

  /** A file that the AI gave back, with what is true again and what is not. */
  let { file }: { file: RestoredFile } = $props();
  const t = $derived(i18n.t.share);
</script>

<h3>{file.name}</h3>
{#if file.restored || !file.missing.length}<p>{t.valuesBack(file.restored)}</p>{/if}
{#if file.missing.length}
  <Notice kind="error" title={t.missing(file.missing.length)}>
    {t.missingHelp}
    <ul>
      {#each file.missing as { token, value } (token)}<li><code>{token}</code> {value}</li>{/each}
    </ul>
  </Notice>
{/if}
{#if file.unknown.length}
  <Notice kind="error" title={t.unknownTokens(file.unknown.length)}>
    <ul>
      {#each file.unknown as token (token)}<li><code>{token}</code></li>{/each}
    </ul>
  </Notice>
{/if}
<Dropped parts={file.removed} />
<button class="btn btn-main" type="button" onclick={() => saveBlob(fromBase64(file.file, file.mime), file.name)}>
  <Icon of={Download} size={17} />{t.downloadRestored}
</button>

<style>
  h3 {
    font-weight: 620;
    overflow-wrap: anywhere;
  }
  ul {
    display: grid;
    gap: 3px;
    max-height: 200px;
    margin-top: 6px;
    overflow: auto;
  }
  li {
    overflow-wrap: anywhere;
  }
</style>
