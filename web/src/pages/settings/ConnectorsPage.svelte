<script lang="ts">
  import { Check } from "lucide";
  import { untrack } from "svelte";
  import Async from "../../components/ui/Async.svelte";
  import Confirm from "../../components/ui/Confirm.svelte";
  import Icon from "../../components/ui/Icon.svelte";
  import Notice from "../../components/ui/Notice.svelte";
  import Page from "../../components/ui/Page.svelte";
  import { connectors } from "../../lib/api/endpoints";
  import type { Connector } from "../../lib/api/types";
  import { explainCode } from "../../lib/i18n/errors";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { signIn } from "../../lib/state/connect";
  import { Resource } from "../../lib/state/resource.svelte";
  import { router } from "../../lib/state/router.svelte";
  import { toasts } from "../../lib/state/toasts.svelte";
  import { tools } from "../../lib/state/tools.svelte";

  /** The accounts of this person at the services that the company opened. */
  const t = $derived(i18n.t.connectors);
  const list = new Resource(connectors.list);
  let leaving = $state.raw<Connector | null>(null);
  let going = $state(0);

  /** How the sign-in ended, when the person comes back from the service. */
  const outcome = $derived(router.path[2]);
  // Nothing was connected, whatever the code says about accounts that were.
  const trouble = $derived(
    outcome && outcome !== "connected" ? ((outcome !== "connector_sign_in" && explainCode(outcome)) || t.notConnected) : "",
  );

  // In the demonstration, the page was never left.
  $effect(() => {
    if (!outcome) return;
    going = 0;
    void untrack(() => Promise.all([list.load(), tools.findConnectors()]));
  });

  async function connect(connector: Connector) {
    going = connector.id;
    try {
      await signIn(connector.id);
    } catch (error) {
      toasts.fail(error);
      going = 0;
    }
  }
</script>

<Page title={t.title} intro={t.intro}>
  {#if outcome === "connected"}<Notice kind="success">{t.connectedNow}</Notice>{/if}
  {#if trouble}<Notice kind="error">{trouble}</Notice>{/if}
  <Async of={list}>
    {#snippet children(all)}
      {#if all.length}
        <ul class="lines" role="list">
          {#each all as connector (connector.id)}
            <li>
              <div class="grow">
                <p class="name">{connector.name}</p>
                <p class="hint">{connector.real_values ? i18n.t.tools.connectorReal(connector.host) : i18n.t.tools.connectorTokens(connector.host)}</p>
                {#if !connector.open}<p class="hint">{t.closedSince}</p>{/if}
                {#if connector.tools.length}
                  <details>
                    <summary>{t.toolsCount(connector.tools.length)}</summary>
                    <ul>
                      {#each connector.tools as tool, n (n)}
                        <li>{tool.title} <span class="hint">{tool.reads ? t.reads : t.asks}</span></li>
                      {/each}
                    </ul>
                  </details>
                {/if}
              </div>
              {#if connector.connected}<span class="state"><Icon of={Check} size={15} />{t.ready}</span>{/if}
              {#if connector.auth === "oauth"}
                {#if connector.connected}
                  <button
                    class="btn btn-quiet btn-small"
                    type="button"
                    aria-label="{t.disconnect} {connector.name}"
                    onclick={() => (leaving = connector)}>{t.disconnect}</button
                  >
                {:else}
                  <button
                    class="btn btn-small"
                    type="button"
                    aria-label="{t.connect} {connector.name}"
                    disabled={going > 0}
                    onclick={() => void connect(connector)}>{t.connect}</button
                  >
                {/if}
              {/if}
            </li>
          {/each}
        </ul>
      {:else}
        <p class="hint">{t.none}</p>
      {/if}
    {/snippet}
  </Async>
</Page>

{#if leaving}
  {@const connector = leaving}
  <Confirm
    title={t.disconnectConfirm(connector.name)}
    help={t.disconnectHelp}
    action={t.disconnect}
    onconfirm={async () => {
      await connectors.disconnect(connector.id);
      await Promise.all([list.load(), tools.findConnectors()]);
      toasts.show(t.disconnected(connector.name));
    }}
    onclose={() => (leaving = null)}
  />
{/if}

<style>
  .lines > li {
    align-items: flex-start;
    flex-wrap: wrap;
  }
  .lines .grow {
    flex: 1 1 260px;
    overflow-wrap: anywhere;
  }
  .name {
    font-weight: 580;
  }
  .state {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: calc(var(--control) - 6px);
    font-weight: 560;
  }
  details {
    margin-top: 4px;
    font-size: var(--text-s);
  }
  summary {
    width: fit-content;
    min-height: 28px;
    cursor: pointer;
  }
  details ul {
    display: grid;
    gap: 4px;
    margin: 2px 0 4px;
    padding-left: 18px;
  }
</style>
