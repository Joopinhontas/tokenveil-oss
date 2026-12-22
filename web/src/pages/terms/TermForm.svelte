<script lang="ts">
  import Field from "../../components/ui/Field.svelte";
  import Notice from "../../components/ui/Notice.svelte";
  import { terms } from "../../lib/api/endpoints";
  import { describeError } from "../../lib/i18n/errors";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { session } from "../../lib/state/session.svelte";
  import { toasts } from "../../lib/state/toasts.svelte";

  let { onadded }: { onadded: () => void } = $props();

  const t = $derived(i18n.t.terms);
  let term = $state("");
  let label = $state("");
  let regex = $state(false);
  let locked = $state(false);
  let problem = $state("");
  let busy = $state(false);

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    problem = "";
    try {
      await terms.add({ term: term.trim(), label: label.trim() || "CUSTOM_TERM", is_regex: regex, locked });
      term = "";
      toasts.show(t.added);
      onadded();
    } catch (error) {
      problem = describeError(error);
    } finally {
      busy = false;
    }
  }
</script>

<form onsubmit={submit}>
  <div class="line">
    <div class="term">
      <Field label={t.term}>
        {#snippet children(field)}
          <input class="input" class:mono={regex} {...field} bind:value={term} placeholder={t.termPlaceholder} autocomplete="off" required />
        {/snippet}
      </Field>
    </div>
    <button class="btn btn-main" type="submit" disabled={busy || !term.trim()}>{t.add}</button>
  </div>
  <details>
    <summary>{t.advanced}</summary>
    <div class="stack">
      <Field label={t.label} help={t.labelHelp} optional>
        {#snippet children(field)}
          <input
            class="input mono"
            {...field}
            bind:value={() => label, (value) => (label = value.toUpperCase().replace(/[^A-Z0-9_]/g, "_"))}
            placeholder={t.labelPlaceholder}
            maxlength="40"
          />
        {/snippet}
      </Field>
      <label class="check"><input type="checkbox" bind:checked={regex} />{t.regex}</label>
      {#if session.isAdmin}
        <label class="check"><input type="checkbox" bind:checked={locked} />{t.lock}</label>
      {/if}
    </div>
  </details>
  {#if problem}<Notice kind="error">{problem}</Notice>{/if}
</form>

<style>
  form {
    display: grid;
    gap: 10px;
  }
  .line {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-end;
    gap: 10px;
  }
  .term {
    flex: 1 1 240px;
  }
  .line .btn {
    min-height: calc(var(--control) + 2px);
  }
  summary {
    width: fit-content;
    padding: 4px 0;
    color: var(--ink-2);
    font-weight: 560;
    cursor: pointer;
  }
  details .stack {
    margin: 10px 0 4px;
  }
</style>
