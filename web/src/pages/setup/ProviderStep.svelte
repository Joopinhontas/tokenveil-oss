<script lang="ts">
  import ConnectionForm from "../../components/admin/ConnectionForm.svelte";
  import PersonalAccounts from "../../components/admin/PersonalAccounts.svelte";
  import Async from "../../components/ui/Async.svelte";
  import Choices from "../../components/ui/Choices.svelte";
  import Notice from "../../components/ui/Notice.svelte";
  import { contract } from "../../lib/api/endpoints";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { Resource } from "../../lib/state/resource.svelte";

  let { ondone }: { ondone: () => void } = $props();

  const t = $derived(i18n.t.contract);
  const list = new Resource(async () => (await contract.list()) ?? []);
  const policy = new Resource(async () => (await contract.policy()) ?? { personal: [] });
  let way = $state<"company" | "personal">("company");
  const anyPersonal = $derived(policy.value?.personal.some((rule) => rule.enabled) ?? false);
</script>

<Async of={list}>
  {#snippet children(connections)}
    {#if connections[0]}
      <Notice kind="success">{i18n.t.setup.providerConnected(connections[0].name)}</Notice>
      <button class="btn btn-main" type="button" onclick={ondone}>{i18n.t.setup.next}</button>
    {:else}
      <p class="question">{t.choiceTitle}</p>
      <Choices
        label={t.choiceTitle}
        value={way}
        options={[
          { value: "company", label: t.choiceCompany, help: t.choiceCompanyHelp },
          { value: "personal", label: t.choicePersonal, help: t.choicePersonalHelp },
        ]}
        onchange={(value) => (way = value)}
      />
      {#if way === "company"}
        <ConnectionForm short onsaved={ondone} />
      {:else}
        <p>{i18n.t.setup.providerPersonalDone}</p>
        <Async of={policy}>
          {#snippet children(current)}
            <PersonalAccounts policy={current} hasContract={false} onsaved={(next) => (policy.value = next)} />
          {/snippet}
        </Async>
        <button class="btn btn-main" type="button" disabled={!anyPersonal} onclick={ondone}>{i18n.t.setup.next}</button>
      {/if}
    {/if}
  {/snippet}
</Async>

<style>
  .question {
    margin-bottom: -8px;
    color: var(--ink-2);
  }
</style>
