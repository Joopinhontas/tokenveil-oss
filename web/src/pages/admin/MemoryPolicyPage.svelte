<script lang="ts">
  import Async from "../../components/ui/Async.svelte";
  import Page from "../../components/ui/Page.svelte";
  import Switch from "../../components/ui/Switch.svelte";
  import { memory } from "../../lib/api/endpoints";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { Resource } from "../../lib/state/resource.svelte";
  import { session } from "../../lib/state/session.svelte";
  import { toasts } from "../../lib/state/toasts.svelte";

  const t = $derived(i18n.t.memory);
  const policy = new Resource(memory.policy);

  async function save(allowed: boolean) {
    try {
      policy.value = await memory.setPolicy(allowed);
      toasts.show(i18n.t.common.saved);
      void session.findFeatures();
    } catch (error) {
      toasts.fail(error);
      await policy.load();
    }
  }
</script>

<Page title={t.title} intro={t.policyIntro}>
  <Async of={policy}>
    {#snippet children(current)}
      {#if current}
        <div class="stack">
          <Switch label={t.policy} help={t.policyHelp} checked={current.allowed} onchange={(allowed) => void save(allowed)} />
          <p class="hint">{t.policyCost}</p>
        </div>
      {/if}
    {/snippet}
  </Async>
</Page>
