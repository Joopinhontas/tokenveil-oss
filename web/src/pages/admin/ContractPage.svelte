<script lang="ts">
  import Async from "../../components/ui/Async.svelte";
  import Notice from "../../components/ui/Notice.svelte";
  import Page from "../../components/ui/Page.svelte";
  import Dialog from "../../components/ui/Dialog.svelte";
  import ConnectionForm from "../../components/admin/ConnectionForm.svelte";
  import PersonalAccounts from "../../components/admin/PersonalAccounts.svelte";
  import Section from "../../components/ui/Section.svelte";
  import { contract } from "../../lib/api/endpoints";
  import type { Connection } from "../../lib/api/types";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { Resource } from "../../lib/state/resource.svelte";
  import { session } from "../../lib/state/session.svelte";
  import { toasts } from "../../lib/state/toasts.svelte";
  import ConnectionRow from "./ConnectionRow.svelte";

  const t = $derived(i18n.t.contract);
  const list = new Resource(async () => (await contract.list()) ?? []);
  const policy = new Resource(async () => (await contract.policy()) ?? { personal: [] });
  const nobodyCanWrite = $derived(
    list.value?.length === 0 && policy.value !== undefined && !policy.value.personal.some((rule) => rule.enabled),
  );

  let editing = $state.raw<Connection | "new" | null>(null);

  function changed() {
    void list.load();
    void session.refreshModels();
  }
</script>

<Page title={t.title} intro={t.intro}>
  {#snippet action()}
    <button class="btn btn-main" type="button" onclick={() => (editing = "new")}>{t.add}</button>
  {/snippet}
  {#if nobodyCanWrite}<Notice kind="error">{t.deadEnd}</Notice>{/if}
  <Async of={list}>
    {#snippet children(connections)}
      {#if connections.length}
        <ul class="lines" role="list">
          {#each connections as connection (connection.id)}
            <ConnectionRow {connection} onedit={() => (editing = connection)} onchanged={changed} />
          {/each}
        </ul>
      {:else if !nobodyCanWrite}
        <p class="hint">{t.empty}</p>
      {/if}
    {/snippet}
  </Async>
  <Section title={t.personal} intro={t.personalIntro}>
    <Async of={policy}>
      {#snippet children(current)}
        <PersonalAccounts policy={current} hasContract={Boolean(list.value?.length)} onsaved={(next) => (policy.value = next)} />
      {/snippet}
    </Async>
  </Section>
  <details>
    <summary>{t.providers.copilot}</summary>
    <p class="copilot">{t.copilotNote}</p>
  </details>
</Page>

{#if editing}
  {@const target = editing}
  <Dialog title={target === "new" ? t.add : target.name} onclose={() => (editing = null)}>
    <ConnectionForm
      connection={target === "new" ? null : target}
      onsaved={() => {
        toasts.show(target === "new" ? t.saved : i18n.t.common.saved);
        editing = null;
        changed();
      }}
    />
  </Dialog>
{/if}

<style>
  .copilot {
    max-width: 62ch;
    color: var(--ink-2);
    text-wrap: pretty;
  }
</style>
