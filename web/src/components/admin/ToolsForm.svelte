<script lang="ts">
  import { toolsPolicy } from "../../lib/api/endpoints";
  import type { ToolsPolicy } from "../../lib/api/types";
  import { describeError } from "../../lib/i18n/errors";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { Resource } from "../../lib/state/resource.svelte";
  import { session } from "../../lib/state/session.svelte";
  import { toasts } from "../../lib/state/toasts.svelte";
  import Async from "../ui/Async.svelte";
  import Field from "../ui/Field.svelte";
  import Notice from "../ui/Notice.svelte";
  import Switch from "../ui/Switch.svelte";

  /** What the conversations may use. Each change is saved at once. */
  const t = $derived(i18n.t.tools);
  const policy = new Resource(toolsPolicy.get);
  let address = $derived(policy.value?.web_address ?? "");
  let problem = $state("");
  let testing = $state(false);
  let found = $state<number | null>(null);

  async function save(changes: Partial<ToolsPolicy>): Promise<boolean> {
    if (!policy.value) return false;
    const { web, web_address, web_provider, code } = { ...policy.value, ...changes };
    problem = "";
    try {
      policy.value = await toolsPolicy.set({ web, web_address, web_provider, code });
      toasts.show(i18n.t.common.saved);
      void session.findFeatures();
      void session.refreshModels();
      return true;
    } catch (error) {
      if ("web_address" in changes) problem = describeError(error);
      else toasts.fail(error);
      return false;
    }
  }

  async function test() {
    found = null;
    testing = true;
    try {
      if (address.trim() !== (policy.value?.web_address ?? "") && !(await save({ web_address: address.trim() || null }))) return;
      found = (await toolsPolicy.test(address)).results;
    } catch (error) {
      problem = describeError(error);
    } finally {
      testing = false;
    }
  }
</script>

<Async of={policy}>
  {#snippet children(current)}
    {#if current}
      <div class="stack">
        <Switch label={t.web} help={t.policyWebHelp} checked={current.web} onchange={(web) => void save({ web })} />
        {#if current.web}
          <div class="stack under">
            <Switch
              label={t.policyProvider}
              help={t.policyProviderHelp}
              checked={current.web_provider}
              onchange={(web_provider) => void save({ web_provider })}
            />
            <form
              class="address"
              onsubmit={(event) => {
                event.preventDefault();
                void test();
              }}
            >
              <Field label={t.policyAddress} help={t.policyAddressHelp} error={problem} optional>
                {#snippet children(field)}
                  <input
                    class="input"
                    {...field}
                    type="url"
                    placeholder={t.policyAddressExample}
                    bind:value={() => address, (value) => ((address = value), (problem = ""), (found = null))}
                    onchange={() => void save({ web_address: address.trim() || null })}
                  />
                {/snippet}
              </Field>
              <div class="row">
                <button class="btn btn-small" type="submit" disabled={testing || !address.trim()}>{t.policyTest}</button>
                <span class="hint" role="status">{found === null ? "" : t.policyFound(found)}</span>
              </div>
            </form>
            {#if !current.web_provider && !current.web_address}<Notice>{t.policyNoEngine}</Notice>{/if}
          </div>
        {/if}
        <Switch
          label={t.code}
          help={current.code_ready ? t.policyCodeHelp : t.policyCodeMissing}
          checked={current.code && current.code_ready}
          disabled={!current.code_ready}
          onchange={(code) => void save({ code })}
        />
      </div>
    {/if}
  {/snippet}
</Async>

<style>
  .under {
    padding: 2px 0 6px 16px;
    border-left: 2px solid var(--line);
  }
  .address {
    display: grid;
    gap: 8px;
  }
</style>
