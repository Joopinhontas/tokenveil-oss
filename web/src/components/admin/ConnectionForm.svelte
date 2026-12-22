<script lang="ts">
  import { untrack } from "svelte";
  import { contract } from "../../lib/api/endpoints";
  import type { Connection } from "../../lib/api/types";
  import { describeError, describeTest } from "../../lib/i18n/errors";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { COMPANY } from "../../lib/providers";
  import { toasts } from "../../lib/state/toasts.svelte";
  import { toLines } from "../../lib/util/text";
  import CredentialFields from "../ui/CredentialFields.svelte";
  import Field from "../ui/Field.svelte";
  import Notice from "../ui/Notice.svelte";
  import GroupsField from "./GroupsField.svelte";

  /** New contract, or change of an existing one. Also the second step of the installation. */
  let {
    connection = null,
    onsaved,
    short = false,
  }: { connection?: Connection | null; onsaved: (connection: Connection) => void; short?: boolean } = $props();

  const t = $derived(i18n.t.contract);
  let provider = $state(untrack(() => connection?.provider ?? "anthropic"));
  let name = $state(untrack(() => connection?.name ?? ""));
  let models = $state(untrack(() => connection?.models.join("\n") ?? ""));
  let groups = $state(untrack(() => connection?.groups ?? []));
  let credentials = $state<Record<string, string>>({});
  let replacing = $state(untrack(() => connection === null));
  let problem = $state("");
  let busy = $state(false);

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    problem = "";
    const input = {
      provider,
      name: name.trim() || t.providers[provider]!,
      models: toLines(models),
      groups: $state.snapshot(groups),
      ...(replacing ? { credentials: $state.snapshot(credentials) } : {}),
    };
    try {
      const saved = await (connection ? contract.update(connection.id, input) : contract.create(input));
      // The server tries a new key at once, and keeps it when the AI refuses it.
      const outcome = saved.test ?? { ok: true };
      if (!outcome.ok && short) {
        // The installation goes on with a contract that answers, or with none.
        await contract.remove(saved.id);
        problem = describeTest(outcome).text;
        return;
      }
      if (!outcome.ok) toasts.show(t.keptRefused(describeTest(outcome).text), "error");
      onsaved(saved);
    } catch (error) {
      problem = describeError(error);
    } finally {
      busy = false;
    }
  }
</script>

{#snippet rest()}
  <Field label={t.models} help={t.modelsHelp} optional>
    {#snippet children(field)}
      <textarea class="input" rows="3" {...field} bind:value={models} spellcheck="false"></textarea>
    {/snippet}
  </Field>
  <GroupsField label={t.access} bind:groups />
{/snippet}

<form class="stack" onsubmit={submit}>
  {#if !connection}
    <Field label={t.provider}>
      {#snippet children({ readonly: _, ...field })}
        <select
          class="input"
          {...field}
          bind:value={
            () => provider,
            (next) => {
              provider = next;
              credentials = {};
            }
          }
        >
          {#each Object.keys(COMPANY) as id (id)}<option value={id}>{t.providers[id]}</option>{/each}
        </select>
      {/snippet}
    </Field>
  {/if}
  {#if replacing}
    {#key provider}<CredentialFields {provider} fields={COMPANY[provider] ?? []} bind:values={credentials} />{/key}
    {#if connection}<p class="hint">{t.replaceHelp}</p>{/if}
  {:else if connection}
    <div class="row">
      <span class="hint">{t.hint(connection.hint)}</span>
      <button class="btn btn-small" type="button" onclick={() => (replacing = true)}>{t.replaceKey}</button>
    </div>
  {/if}
  {#if !short}
    <Field label={t.name} optional>
      {#snippet children(field)}
        <input class="input" {...field} bind:value={name} placeholder={t.namePlaceholder} maxlength="80" />
      {/snippet}
    </Field>
    {@render rest()}
  {/if}
  {#if problem}<Notice kind="error">{problem}</Notice>{/if}
  <button class="btn btn-main" type="submit" disabled={busy}>
    {busy ? i18n.t.common.testing : replacing ? t.save : i18n.t.common.save}
  </button>
</form>
