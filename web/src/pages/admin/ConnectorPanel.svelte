<script lang="ts">
  import { Pencil, RefreshCw, Trash2 } from "lucide";
  import Confirm from "../../components/ui/Confirm.svelte";
  import Dialog from "../../components/ui/Dialog.svelte";
  import Icon from "../../components/ui/Icon.svelte";
  import Menu from "../../components/ui/Menu.svelte";
  import Notice from "../../components/ui/Notice.svelte";
  import Switch from "../../components/ui/Switch.svelte";
  import { adminConnectors } from "../../lib/api/endpoints";
  import type { AdminConnector } from "../../lib/api/types";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { signIn } from "../../lib/state/connect";
  import { toasts } from "../../lib/state/toasts.svelte";
  import ConnectorForm from "./ConnectorForm.svelte";
  import ConnectorTools from "./ConnectorTools.svelte";

  let {
    connector,
    open = false,
    onchanged,
    onremoved,
  }: { connector: AdminConnector; open?: boolean; onchanged: (connector: AdminConnector) => void; onremoved: () => void } = $props();

  const t = $derived(i18n.t.connectors);
  const unseen = $derived(connector.tools.filter((tool) => !tool.current).length);
  const usable = $derived(connector.tools.filter((tool) => tool.current && tool.usable).length);
  const facts = $derived([connector.host, connector.enabled ? t.isOpen : t.isClosed, t.toolsUsable(usable)]);
  const mustSignIn = $derived(connector.auth === "oauth" && connector.connected === false);
  // Where it starts. After that the person opens and closes it.
  let shown = $state((() => open)());
  let asking = $state<"" | "edit" | "remove" | "values">("");
  let busy = $state(false);

  async function doing(work: () => Promise<AdminConnector | void>) {
    busy = true;
    try {
      const changed = await work();
      if (changed) onchanged({ ...changed, connected: connector.connected! });
    } catch (error) {
      toasts.fail(error);
    } finally {
      busy = false;
    }
  }
</script>

<li>
  <details bind:open={shown}>
    <summary>
      <span class="name">{connector.name}</span>
      {#if unseen}<span class="tag new">{t.toReviewCount(unseen)}</span>{/if}
      <span class="hint">{facts.join(", ")}</span>
    </summary>
    <div class="stack inside">
      <Switch
        label={t.open}
        help={t.openHelp}
        checked={connector.enabled}
        disabled={busy}
        onchange={(enabled) => void doing(() => adminConnectors.change(connector.id, { enabled }))}
      />
      <Switch
        label={t.realValues}
        help={t.realValuesHelp(connector.host)}
        checked={connector.real_values}
        disabled={busy}
        onchange={(on) => (on ? (asking = "values") : void doing(() => adminConnectors.change(connector.id, { real_values: false })))}
      />
      {#if mustSignIn}
        <Notice>
          {t.signInFirst}
          {#snippet action()}
            <button class="btn btn-small" type="button" disabled={busy} onclick={() => void doing(() => signIn(connector.id))}
              >{t.connectMine}</button
            >
          {/snippet}
        </Notice>
      {/if}
      <div class="row">
        <h3>{t.tools}</h3>
        <button
          class="btn btn-small"
          type="button"
          disabled={busy || mustSignIn}
          onclick={() =>
            void doing(async () => {
              const read = await adminConnectors.refresh(connector.id);
              toasts.show(t.read(read.tools.length));
              return read;
            })}><Icon of={RefreshCw} size={14} />{t.refresh}</button
        >
      </div>
      {#if connector.tools.length}
        <p class="hint">{t.toolsHelp}</p>
        <ConnectorTools {connector} onchanged={(changed) => onchanged({ ...changed, connected: connector.connected! })} />
      {:else}
        <p class="hint">{t.noTools}</p>
      {/if}
    </div>
  </details>
  <Menu
    label="{i18n.t.common.more}, {connector.name}"
    items={[
      { label: i18n.t.common.edit, icon: Pencil, onselect: () => (asking = "edit") },
      { label: i18n.t.common.delete, icon: Trash2, danger: true, onselect: () => (asking = "remove") },
    ]}
  />
</li>

{#if asking === "edit"}
  <Dialog title={connector.name} onclose={() => (asking = "")}>
    <ConnectorForm
      {connector}
      ondone={(saved) => {
        onchanged({ ...saved, connected: connector.connected! });
        toasts.show(i18n.t.common.saved);
        asking = "";
      }}
    />
  </Dialog>
{:else if asking === "values"}
  <Confirm
    title={t.realValuesConfirm(connector.name)}
    help={t.realValuesWarning(connector.host)}
    action={t.realValuesAction}
    onconfirm={async () => {
      const changed = await adminConnectors.change(connector.id, { real_values: true });
      onchanged({ ...changed, connected: connector.connected! });
    }}
    onclose={() => (asking = "")}
  />
{:else if asking === "remove"}
  <Confirm
    title={t.removeConfirm(connector.name)}
    help={t.removeHelp}
    onconfirm={async () => {
      await adminConnectors.remove(connector.id);
      onremoved();
    }}
    onclose={() => (asking = "")}
  />
{/if}

<style>
  li {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 10px 0;
    border-bottom: 1px solid var(--line);
  }
  details {
    flex: 1;
    min-width: 0;
  }
  summary {
    min-height: var(--control);
    cursor: pointer;
    overflow-wrap: anywhere;
  }
  summary .hint {
    display: block;
    padding-left: 1.1em;
  }
  .name {
    font-weight: 600;
  }
  .new {
    margin-left: 6px;
    border-color: var(--ink);
    color: var(--ink);
    font-weight: 620;
  }
  .inside {
    padding: 14px 0 10px;
  }
  h3 {
    flex: 1;
    font-size: var(--text-ui);
    font-weight: 620;
  }
</style>
