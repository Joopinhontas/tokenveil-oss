<script lang="ts">
  import { Check, KeyRound, Lock, Pencil, PlugZap, Star, Trash2, TriangleAlert } from "lucide";
  import Confirm from "../../components/ui/Confirm.svelte";
  import Icon from "../../components/ui/Icon.svelte";
  import Menu from "../../components/ui/Menu.svelte";
  import { contract } from "../../lib/api/endpoints";
  import type { Connection } from "../../lib/api/types";
  import { describeTest } from "../../lib/i18n/errors";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { toasts } from "../../lib/state/toasts.svelte";
  import { formatDateTime } from "../../lib/util/time";

  let { connection, onedit, onchanged }: { connection: Connection; onedit: () => void; onchanged: () => void } = $props();

  const t = $derived(i18n.t.contract);
  const broken = $derived(connection.state !== "ok");
  const facts = $derived([
    t.providers[connection.provider] ?? connection.provider,
    connection.models.length ? t.modelsCount(connection.models.length) : t.modelsAllInList,
    connection.groups.length ? connection.groups.join(", ") : t.everyoneInList,
    t.hint(connection.hint),
  ]);
  let testing = $state(false);
  let removing = $state(false);

  async function test() {
    testing = true;
    try {
      const result = await contract.test(connection.id);
      toasts.show(describeTest(result).text, result.ok ? undefined : "error");
      onchanged();
    } catch (error) {
      toasts.fail(error);
    } finally {
      testing = false;
    }
  }
  function makeDefault() {
    contract.makeDefault(connection.id).then(onchanged, (error) => toasts.fail(error));
  }
</script>

<li class="connection">
  <div class="grow">
    <p class="name">
      {connection.name}
      {#if connection.is_default}<span class="tag"><Icon of={Star} size={12} />{t.isDefault}</span>{/if}
      {#if connection.locked}<span class="tag"><Icon of={Lock} size={12} />{i18n.t.common.locked}</span>{/if}
    </p>
    <p class="hint">{facts.join(", ")}</p>
    {#if broken}
      <p class="what">{t.actions[connection.state]}</p>
      {#if connection.state === "revoked" && !connection.locked}
        <button class="btn btn-small" type="button" onclick={onedit}><Icon of={KeyRound} size={14} />{t.replaceKey}</button>
      {/if}
    {/if}
  </div>
  <span class="state" class:broken title={connection.checked_at ? t.checked(formatDateTime(connection.checked_at)) : undefined}>
    <Icon of={broken ? TriangleAlert : Check} size={15} />{testing ? i18n.t.common.testing : t.states[connection.state]}
  </span>
  <Menu
    label="{i18n.t.common.more}, {connection.name}"
    items={[
      ...(connection.locked ? [] : [{ label: i18n.t.common.edit, icon: Pencil, onselect: onedit }]),
      { label: i18n.t.common.test, icon: PlugZap, onselect: () => void test() },
      ...(connection.is_default || connection.locked ? [] : [{ label: t.makeDefault, icon: Star, onselect: makeDefault }]),
      ...(connection.locked
        ? []
        : [{ label: i18n.t.common.delete, icon: Trash2, danger: true, onselect: () => (removing = true) }]),
    ]}
  />
</li>

{#if removing}
  <Confirm
    title={t.removeConfirm(connection.name)}
    help={t.removeHelp}
    onconfirm={async () => {
      await contract.remove(connection.id);
      onchanged();
    }}
    onclose={() => (removing = false)}
  />
{/if}

<style>
  li.connection {
    align-items: flex-start;
  }
  .name {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .what {
    margin: 8px 0;
    text-wrap: pretty;
  }
  .state {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-weight: 560;
    white-space: nowrap;
  }
  .broken {
    color: var(--bare);
  }
</style>
