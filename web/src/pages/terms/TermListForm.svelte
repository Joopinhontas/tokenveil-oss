<script lang="ts">
  import { Upload } from "lucide";
  import { tick, untrack } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import Dialog from "../../components/ui/Dialog.svelte";
  import Field from "../../components/ui/Field.svelte";
  import Icon from "../../components/ui/Icon.svelte";
  import Notice from "../../components/ui/Notice.svelte";
  import { termLists } from "../../lib/api/endpoints";
  import type { TermListInfo, TermListPreview } from "../../lib/api/types";
  import { describeError } from "../../lib/i18n/errors";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { decodeText } from "../../lib/util/text";
  import { formatNumber } from "../../lib/util/time";

  /** `list` is replaced, or a new one is added. Nothing is stored before its preview was shown. */
  let { list, onclose, onsaved }: { list: TermListInfo | null; onclose: () => void; onsaved: () => void } = $props();

  const t = $derived(i18n.t.terms.lists);
  let picker: HTMLInputElement;
  let name = $state(untrack(() => list?.name ?? ""));
  let text = $state("");
  let category = $state("");
  let preview = $state.raw<TermListPreview | null>(null);
  let result = $state<HTMLElement>();
  const keep = new SvelteSet<string>();
  let problem = $state("");
  let busy = $state(false);
  const total = $derived((preview?.terms ?? 0) + keep.size);
  const ready = $derived(Boolean(name.trim() && text.trim()) && !busy && (!preview || total > 0));

  function changed() {
    preview = null;
    problem = "";
    keep.clear();
  }

  async function read(file: File | undefined) {
    if (!file) return;
    changed();
    const content = decodeText(new Uint8Array(await file.arrayBuffer()));
    if (content === null) {
      problem = t.fileInvalid;
      return;
    }
    text = content;
    name ||= file.name.replace(/\.\w+$/, "");
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    problem = "";
    const body = { name: name.trim(), text, category: category.trim() || t.categoryPlaceholder, keep: [...keep] };
    try {
      if (!preview) {
        preview = await termLists.preview(body);
        await tick();
        result?.scrollIntoView({ block: "nearest" });
      } else {
        await (list ? termLists.replace(list.id, body) : termLists.add(body));
        onsaved();
      }
    } catch (error) {
      problem = describeError(error);
    } finally {
      busy = false;
    }
  }
</script>

<Dialog title={list ? t.replaceTitle(list.name) : t.add} {onclose} width={620}>
  <form class="stack" onsubmit={submit}>
    {#if list}<p class="hint">{t.replaceHelp}</p>{/if}
    <Field label={t.name}>
      {#snippet children(field)}
        <input class="input" {...field} bind:value={name} placeholder={t.namePlaceholder} maxlength="100" autocomplete="off" required />
      {/snippet}
    </Field>
    <Field label={t.text} help={t.textHelp}>
      {#snippet children(field)}
        <textarea
          class="input"
          {...field}
          bind:value={text}
          oninput={changed}
          placeholder={t.textPlaceholder}
          rows="6"
          autocomplete="off"
          spellcheck="false"
          required
        ></textarea>
      {/snippet}
    </Field>
    <div>
      <button class="btn" type="button" onclick={() => picker.click()}><Icon of={Upload} size={16} />{t.file}</button>
      <input
        bind:this={picker}
        type="file"
        accept=".csv,.tsv,.txt,text/csv,text/plain"
        hidden
        onchange={(event) => {
          void read(event.currentTarget.files?.[0]);
          event.currentTarget.value = "";
        }}
      />
    </div>
    <Field label={t.category} help={t.categoryHelp} optional>
      {#snippet children(field)}
        <input
          class="input mono"
          {...field}
          bind:value={category}
          oninput={changed}
          placeholder={t.categoryPlaceholder}
          maxlength="40"
          autocomplete="off"
        />
      {/snippet}
    </Field>
    {#if preview}
      {@const { categories, duplicates, short_forms, set_aside, set_aside_count, ignored_columns, examples } = preview}
      <div bind:this={result} class="stack">
        <Notice title={t.count(formatNumber(total), total > 1)}>
          <ul role="list">
            {#if Object.keys(categories).length > 1}
              <li>
                {Object.entries(categories)
                  .map(([type, count]) => `${i18n.type(type)} ${formatNumber(count)}`)
                  .join(", ")}
              </li>
            {/if}
            {#if examples.length}<li>{t.examples(examples.join(", "))}</li>{/if}
            {#if duplicates}<li>{t.duplicates(formatNumber(duplicates), duplicates > 1)}</li>{/if}
            {#if short_forms}<li>{t.shortForms(formatNumber(short_forms), short_forms > 1)}</li>{/if}
            {#if ignored_columns}<li>{t.ignoredColumns(ignored_columns)}</li>{/if}
          </ul>
        </Notice>
        {#if set_aside.length}
          <fieldset>
            <legend>{t.aside(formatNumber(set_aside_count), set_aside_count > 1)}</legend>
            <p class="hint">{t.asideHelp}</p>
            <ul class="aside" role="list">
              {#each set_aside as { term, reason } (term)}
                <li>
                  <label class="check">
                    <input
                      type="checkbox"
                      checked={keep.has(term)}
                      onchange={(event) => (event.currentTarget.checked ? keep.add(term) : keep.delete(term))}
                    />
                    <span><strong>{term}</strong> <span class="hint">{t.reasons[reason] ?? ""}</span></span>
                  </label>
                </li>
              {/each}
            </ul>
            {#if set_aside.length < set_aside_count}<p class="hint">{t.asideMore(formatNumber(set_aside.length))}</p>{/if}
          </fieldset>
        {/if}
      </div>
    {/if}
    {#if problem}<Notice kind="error">{problem}</Notice>{/if}
    <button class="btn btn-main" type="submit" disabled={!ready}>
      {preview ? t.save(formatNumber(total), total > 1) : t.check}
    </button>
  </form>
</Dialog>

<style>
  textarea {
    min-height: 120px;
    resize: vertical;
  }
  fieldset {
    display: grid;
    gap: 6px;
    min-width: 0;
    padding: 0;
    border: 0;
  }
  legend {
    padding: 0;
    font-weight: 620;
  }
  .aside {
    max-height: 240px;
    overflow: auto;
  }
  .aside li {
    padding: 6px 0;
  }
  strong {
    font-weight: 560;
    overflow-wrap: anywhere;
  }
</style>
