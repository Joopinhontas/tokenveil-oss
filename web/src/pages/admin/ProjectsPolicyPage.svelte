<script lang="ts">
  import Async from "../../components/ui/Async.svelte";
  import Field from "../../components/ui/Field.svelte";
  import Page from "../../components/ui/Page.svelte";
  import Switch from "../../components/ui/Switch.svelte";
  import { projects } from "../../lib/api/endpoints";
  import type { ProjectsPolicy } from "../../lib/api/types";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { Resource } from "../../lib/state/resource.svelte";
  import { toasts } from "../../lib/state/toasts.svelte";
  import Ownerships from "./Ownerships.svelte";

  const t = $derived(i18n.t.projects);
  const policy = new Resource(projects.policy);

  async function save(changes: Partial<ProjectsPolicy>) {
    try {
      policy.value = await projects.setPolicy(changes);
      toasts.show(i18n.t.common.saved);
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
          <Switch
            label={t.policySharing}
            help={t.policySharingHelp}
            checked={current.sharing}
            onchange={(sharing) => void save({ sharing })}
          />
          <Field label={t.policyLimit} help={t.policyLimitHelp}>
            {#snippet children(field)}
              <input
                class="input"
                {...field}
                type="number"
                min="1000"
                max="1000000"
                step="1000"
                value={current.knowledge_tokens}
                onchange={(event) => {
                  if (event.currentTarget.reportValidity()) void save({ knowledge_tokens: event.currentTarget.valueAsNumber });
                }}
              />
            {/snippet}
          </Field>
        </div>
      {/if}
    {/snippet}
  </Async>
  <Ownerships />
</Page>

<style>
  .input {
    max-width: 200px;
  }
</style>
