<script lang="ts">
  import { Plus } from "lucide";
  import Async from "../../components/ui/Async.svelte";
  import Dialog from "../../components/ui/Dialog.svelte";
  import Icon from "../../components/ui/Icon.svelte";
  import Notice from "../../components/ui/Notice.svelte";
  import Page from "../../components/ui/Page.svelte";
  import { adminConnectors } from "../../lib/api/endpoints";
  import type { AdminConnector } from "../../lib/api/types";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { Resource } from "../../lib/state/resource.svelte";
  import { router } from "../../lib/state/router.svelte";
  import { session } from "../../lib/state/session.svelte";
  import ConnectorForm from "./ConnectorForm.svelte";
  import ConnectorPanel from "./ConnectorPanel.svelte";

  const t = $derived(i18n.t.connectors);
  const list = new Resource(adminConnectors.list);
  let adding = $state(false);
  /** The one just added starts open: its tools are to be read. */
  let added = $state(0);

  function put(connector: AdminConnector) {
    if (!list.value) return;
    const known = list.value.connectors.some((one) => one.id === connector.id);
    const connectors = known
      ? list.value.connectors.map((one) => (one.id === connector.id ? connector : one))
      : [...list.value.connectors, connector];
    list.value = { ...list.value, connectors };
    void session.findFeatures();
  }
</script>

<Page title={t.title} intro={t.adminIntro}>
  {#snippet action()}
    <button class="btn btn-main" type="button" disabled={!list.value} onclick={() => (adding = true)}
      ><Icon of={Plus} size={16} />{t.add}</button
    >
  {/snippet}
  {#if router.path[2] === "connected"}<Notice kind="success">{t.connectedAdmin}</Notice>{/if}
  <Async of={list}>
    {#snippet children(found)}
      {#if found?.connectors.length}
        <ul class="all" role="list">
          {#each found.connectors as connector (connector.id)}
            <ConnectorPanel
              {connector}
              open={connector.id === added || found.connectors.length === 1}
              onchanged={put}
              onremoved={() => {
                void list.load();
                void session.findFeatures();
              }}
            />
          {/each}
        </ul>
      {:else}
        <p class="hint">{t.noneYet}</p>
      {/if}
    {/snippet}
  </Async>
</Page>

{#if adding}
  <Dialog title={t.add} onclose={() => (adding = false)}>
    <ConnectorForm
      ready={list.value?.ready ?? []}
      ondone={(connector) => {
        added = connector.id;
        put({ ...connector, connected: connector.auth !== "oauth" });
        adding = false;
      }}
    />
  </Dialog>
{/if}

<style>
  .all {
    padding: 0;
    border-top: 1px solid var(--line);
    list-style: none;
  }
</style>
