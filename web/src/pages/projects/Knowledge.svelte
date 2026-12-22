<script lang="ts">
  import { FileText, NotepadText, Trash2 } from "lucide";
  import Async from "../../components/ui/Async.svelte";
  import Confirm from "../../components/ui/Confirm.svelte";
  import Dialog from "../../components/ui/Dialog.svelte";
  import DropFiles from "../../components/ui/DropFiles.svelte";
  import Field from "../../components/ui/Field.svelte";
  import Icon from "../../components/ui/Icon.svelte";
  import Section from "../../components/ui/Section.svelte";
  import Working from "../../components/ui/Working.svelte";
  import { projects } from "../../lib/api/endpoints";
  import type { ProjectDetail, ProjectItem } from "../../lib/api/types";
  import { describeError } from "../../lib/i18n/errors";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { Resource } from "../../lib/state/resource.svelte";
  import { session } from "../../lib/state/session.svelte";
  import { toasts } from "../../lib/state/toasts.svelte";
  import ItemDialog from "./ItemDialog.svelte";

  let { project, readOnly, onchanged }: { project: ProjectDetail; readOnly: boolean; onchanged: () => void } = $props();

  const FORMATS = ".docx,.xlsx,.pptx,.pdf,.txt,.md,.log,.csv,.tsv,.json,.png,.jpg,.jpeg";
  const t = $derived(i18n.t.projects);
  const items = new Resource(() => projects.items(project.id));
  const share = $derived(project.tokens / project.knowledge_tokens);
  const percent = (tokens: number) => Math.max(tokens ? 1 : 0, Math.round((tokens / project.knowledge_tokens) * 100));
  let picker = $state<HTMLInputElement>();
  let writing = $state(false);
  let reading = $state("");
  let busy = $state(false);
  let dragging = $state(false);
  const accepts = $derived(!readOnly && session.readsFiles && !reading && !writing);
  let name = $state("");
  let text = $state("");
  let opened = $state.raw<ProjectItem | null>(null);
  let removing = $state.raw<ProjectItem | null>(null);

  async function refresh() {
    await items.load();
    onchanged();
  }

  async function addText() {
    if (busy) return;
    busy = true;
    try {
      await projects.addText(project.id, name.trim(), text);
      writing = false;
      name = text = "";
      await refresh();
    } catch (error) {
      toasts.fail(error);
    } finally {
      busy = false;
    }
  }

  async function addFiles(files: File[]) {
    if (!files.length || reading) return;
    let added = 0;
    for (const file of files) {
      reading = file.name;
      try {
        const item = await projects.addFile(project.id, file);
        added++;
        // Opened at once: what was read is what the AI will get, so the person has to see it.
        if (files.length === 1) opened = item;
        await refresh();
      } catch (error) {
        if (files.length === 1) toasts.fail(error);
        else toasts.show(t.fileProblem(file.name, describeError(error)), "error");
      }
    }
    reading = "";
    if (added && files.length > 1) toasts.show(t.filesAdded(added));
  }
</script>

<DropFiles {accepts} bind:over={dragging} onfiles={(files) => void addFiles(files)} />

<Section title={t.knowledge}>
  {#if dragging}<p class="drop">{i18n.t.composer.drop}</p>{/if}
  {#if !readOnly}
    <div class="row">
      {#if session.readsFiles}
        <button class="btn" type="button" disabled={reading !== ""} onclick={() => picker?.click()}>{t.addFile}</button>
      {/if}
      <button class="btn btn-quiet" type="button" onclick={() => (writing = true)}>{t.addText}</button>
      <input
        bind:this={picker}
        type="file"
        multiple
        hidden
        accept={FORMATS}
        onchange={(event) => {
          const files = [...(event.currentTarget.files ?? [])];
          event.currentTarget.value = "";
          void addFiles(files);
        }}
      />
    </div>
  {/if}
  {#if reading}
    <Working label={t.reading(reading)} />
  {/if}
  {#if project.tokens}
    <div class="usage">
      <progress max="1" value={Math.min(1, share)} aria-label={t.knowledge}></progress>
      <p class="hint">{share > 1 ? t.tooLarge : t.usage(percent(project.tokens))}</p>
    </div>
  {/if}
  <Async of={items}>
    {#snippet children(list)}
      {#if list.length}
        <ul class="lines" role="list">
          {#each list as item (item.id)}
            <li>
              <Icon of={item.kind === "file" ? FileText : NotepadText} size={17} />
              <div class="grow">
                <button class="name" type="button" onclick={() => (opened = item)}>{item.name}</button>
                <p class="hint">{t.itemFacts(percent(item.tokens), item.created_by)}</p>
              </div>
              {#if !readOnly}
                <button class="icon-btn" type="button" aria-label={t.removeItem(item.name)} onclick={() => (removing = item)}>
                  <Icon of={Trash2} size={16} />
                </button>
              {/if}
            </li>
          {/each}
        </ul>
      {:else if !reading}
        <p class="hint">{t.noItem}</p>
      {/if}
    {/snippet}
  </Async>
</Section>

{#if writing}
  <Dialog title={t.addText} onclose={() => (writing = false)}>
    <form class="stack" onsubmit={(event) => (event.preventDefault(), void addText())}>
      <Field label={t.textName}>
        {#snippet children(field)}<input class="input" {...field} bind:value={name} maxlength="200" required />{/snippet}
      </Field>
      <Field label={t.text}>
        {#snippet children(field)}<textarea class="input" rows="8" {...field} bind:value={text} required></textarea>{/snippet}
      </Field>
      <button class="btn btn-main" type="submit" disabled={busy || !name.trim() || !text.trim()}>{t.add}</button>
    </form>
  </Dialog>
{:else if opened}
  <ItemDialog project={project.id} item={opened} onclose={() => (opened = null)} />
{:else if removing}
  {@const item = removing}
  <Confirm
    title={t.removeItemConfirm(item.name)}
    help={t.removeItemHelp}
    onconfirm={async () => {
      await projects.removeItem(project.id, item.id);
      await refresh();
    }}
    onclose={() => (removing = null)}
  />
{/if}

<style>
  .drop {
    padding: 28px 16px;
    border: 2px dashed var(--edge);
    border-radius: var(--r-panel);
    background: var(--sunk);
    font-weight: 620;
    text-align: center;
  }
  .usage {
    display: grid;
    gap: 6px;
  }
  progress {
    width: 100%;
    height: 8px;
    border: 1px solid var(--edge);
    border-radius: 4px;
    background: var(--sunk);
    appearance: none;
    overflow: hidden;
  }
  progress::-webkit-progress-bar {
    background: var(--sunk);
  }
  progress::-webkit-progress-value {
    background: var(--ink);
  }
  progress::-moz-progress-bar {
    background: var(--ink);
  }
  .name {
    font-weight: 560;
    text-align: left;
    text-decoration: underline;
    text-decoration-color: var(--edge);
    text-underline-offset: 3px;
    overflow-wrap: anywhere;
  }
  .name:hover {
    text-decoration-color: currentcolor;
  }
</style>
