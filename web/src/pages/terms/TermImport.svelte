<script lang="ts">
  import { Upload } from "lucide";
  import Icon from "../../components/ui/Icon.svelte";
  import Notice from "../../components/ui/Notice.svelte";
  import { terms } from "../../lib/api/endpoints";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { toasts } from "../../lib/state/toasts.svelte";
  import { readCandidates, type Candidate } from "./candidates";

  let { onimported }: { onimported: () => void } = $props();

  const t = $derived(i18n.t.terms);
  let picker: HTMLInputElement;
  let list = $state<(Candidate & { chosen: boolean })[]>([]);
  let invalid = $state(false);
  let busy = $state(false);
  const chosen = $derived(list.filter((item) => item.chosen));

  async function read(file: File | undefined) {
    if (!file) return;
    const candidates = readCandidates(await file.text());
    invalid = !candidates;
    list = (candidates ?? []).map((item) => ({ ...item, chosen: item.suggested }));
  }

  async function run() {
    busy = true;
    try {
      const { imported } = await terms.import(
        chosen.map(({ term, label }) => ({ term, label, is_regex: false })),
      );
      toasts.show(t.imported(imported));
      list = [];
      onimported();
    } catch (error) {
      toasts.fail(error);
    } finally {
      busy = false;
    }
  }
</script>

<details>
  <summary>{t.importTitle}</summary>
  <div class="stack">
  <p class="hint">{t.importIntro} <code>{t.importExample}</code></p>
  <div class="row">
    <button class="btn" type="button" onclick={() => picker.click()}><Icon of={Upload} size={16} />{t.importFile}</button>
    <input
      bind:this={picker}
      type="file"
      accept=".json,application/json"
      hidden
      onchange={(event) => {
        void read(event.currentTarget.files?.[0]);
        event.currentTarget.value = "";
      }}
    />
  </div>
  {#if invalid}<Notice kind="error">{t.importInvalid}</Notice>{/if}
  {#if list.length}
    <p class="hint">{t.suggestedOnly}</p>
    <label class="check">
      <input
        type="checkbox"
        checked={chosen.length === list.length}
        indeterminate={chosen.length > 0 && chosen.length < list.length}
        onchange={(event) => {
          for (const item of list) item.chosen = event.currentTarget.checked;
        }}
      />
      {t.selectAll}
    </label>
    <ul class="lines" role="list">
      {#each list as item (item.term)}
        <li>
          <label class="check grow">
            <input type="checkbox" bind:checked={item.chosen} />
            <span>
              <strong>{item.term}</strong>
              <span class="hint">{i18n.type(item.label)}{item.source ? `, ${t.source.toLowerCase()} ${item.source}` : ""}</span>
            </span>
          </label>
        </li>
      {/each}
    </ul>
    <div>
      <button class="btn btn-main" type="button" disabled={busy || !chosen.length} onclick={run}>
        {t.importCount(chosen.length)}
      </button>
    </div>
  {/if}
  </div>
</details>

<style>
  summary {
    width: fit-content;
    padding: 4px 0;
    color: var(--ink-2);
    font-weight: 560;
    cursor: pointer;
  }
  details .stack {
    margin-top: 10px;
  }
  strong {
    display: block;
    font-weight: 560;
    overflow-wrap: anywhere;
  }
  .lines {
    max-height: 420px;
    overflow: auto;
  }
</style>
