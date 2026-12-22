<script lang="ts">
  import Async from "../../components/ui/Async.svelte";
  import Dialog from "../../components/ui/Dialog.svelte";
  import Notice from "../../components/ui/Notice.svelte";
  import { projects } from "../../lib/api/endpoints";
  import type { ProjectItem } from "../../lib/api/types";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { Resource } from "../../lib/state/resource.svelte";

  /** The text of a document, exactly as the AI may get it once masked. */
  let { project, item, onclose }: { project: number; item: ProjectItem; onclose: () => void } = $props();

  const t = $derived(i18n.t.projects);
  const full = new Resource(() => projects.item(project, item.id));
  const notes = $derived((item.notes ?? []).flatMap(({ note, pages }) => t.notes[note]?.(pages ?? []) ?? []));
</script>

<Dialog title={item.name} width={620} {onclose}>
  {#each notes as note (note)}<Notice>{note}</Notice>{/each}
  <p class="hint">{t.itemHelp}</p>
  <Async of={full}>
    {#snippet children(value)}
      <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
      <div class="text" tabindex="0" role="region" aria-label={item.name}>{value.content}</div>
    {/snippet}
  </Async>
</Dialog>

<style>
  .text {
    max-height: 46vh;
    padding: 12px 14px;
    border: 1px solid var(--line);
    border-radius: var(--r-field);
    background: var(--sunk);
    overflow: auto;
    overflow-wrap: anywhere;
    white-space: pre-wrap;
  }
</style>
