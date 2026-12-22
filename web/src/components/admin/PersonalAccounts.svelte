<script lang="ts">
  import { contract } from "../../lib/api/endpoints";
  import type { ConnectionPolicy, PersonalRule } from "../../lib/api/types";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { PERSONAL } from "../../lib/providers";
  import { session } from "../../lib/state/session.svelte";
  import { toasts } from "../../lib/state/toasts.svelte";
  import Dialog from "../ui/Dialog.svelte";
  import Choices from "../ui/Choices.svelte";
  import Switch from "../ui/Switch.svelte";
  import GroupsField from "./GroupsField.svelte";

  /** One switch per provider, all off until the administrator says otherwise. */
  let {
    policy,
    hasContract,
    onsaved,
  }: { policy: ConnectionPolicy; hasContract: boolean; onsaved: (policy: ConnectionPolicy) => void } = $props();

  const t = $derived(i18n.t.contract);
  const rules = $derived(
    PERSONAL.map(({ id, name }) => ({
      name,
      rule: policy.personal.find((rule) => rule.provider === id) ?? { provider: id, enabled: false, groups: [] },
    })),
  );
  const isLocked = $derived(policy.locked?.includes("personal") ?? false);

  let switchingOff = $state.raw<{ name: string; rule: PersonalRule } | null>(null);
  let limiting = $state.raw<{ name: string; rule: PersonalRule } | null>(null);
  let stored = $state<"keep" | "delete">("keep");
  let groups = $state<string[]>([]);
  let busy = $state(false);

  async function save(changed: PersonalRule) {
    busy = true;
    try {
      const others = policy.personal.filter((rule) => rule.provider !== changed.provider);
      onsaved(await contract.setPolicy([...others, changed], stored));
      switchingOff = limiting = null;
      stored = "keep";
      void session.refreshAccount();
    } catch (error) {
      toasts.fail(error);
    } finally {
      busy = false;
    }
  }

  function consequence(rule: PersonalRule): string {
    if (rule.groups.length) return t.personalOnGroups(rule.groups.join(", "));
    return hasContract ? t.personalOn : t.personalNoContract;
  }
</script>

<p class="hint">{t.personalOff}</p>
<ul class="lines" role="list">
  {#each rules as { name, rule } (rule.provider)}
    <li>
      <Switch
        label={name}
        help={rule.enabled ? consequence(rule) : undefined}
        checked={rule.enabled}
        disabled={busy || isLocked}
        onchange={(enabled) => {
          if (enabled) void save({ ...rule, enabled });
          else switchingOff = { name, rule };
        }}
      />
      {#if rule.enabled && !isLocked}
        <button
          class="btn btn-small"
          type="button"
          aria-label="{t.limit}, {name}"
          onclick={() => {
            groups = [...rule.groups];
            limiting = { name, rule };
          }}>{t.groups}</button
        >
      {/if}
    </li>
  {/each}
</ul>
{#if isLocked}<p class="hint">{i18n.t.common.lockedHelp}</p>{/if}

{#if switchingOff}
  {@const { name, rule } = switchingOff}
  <Dialog title={t.offTitle(name)} onclose={() => (switchingOff = null)}>
    <p>{t.offHelp(rule.stored ?? 0)}</p>
    {#if rule.stored !== 0}
      <Choices
        label={t.offTitle(name)}
        value={stored}
        options={[
          { value: "keep", label: t.keepStored, help: t.keepStoredHelp },
          { value: "delete", label: t.deleteStored, help: t.deleteStoredHelp },
        ]}
        onchange={(value) => (stored = value)}
      />
    {/if}
    <div class="actions">
      <button class="btn" type="button" onclick={() => (switchingOff = null)}>{i18n.t.common.cancel}</button>
      <button class="btn btn-danger" type="button" disabled={busy} onclick={() => save({ ...rule, enabled: false })}>
        {t.offAction}
      </button>
    </div>
  </Dialog>
{:else if limiting}
  {@const { name, rule } = limiting}
  <Dialog title="{t.limit}, {name}" onclose={() => (limiting = null)}>
    <form
      class="stack"
      onsubmit={(event) => {
        event.preventDefault();
        void save({ ...rule, groups: $state.snapshot(groups) });
      }}
    >
      <GroupsField label={t.access} bind:groups />
      <button class="btn btn-main" type="submit" disabled={busy}>{i18n.t.common.save}</button>
    </form>
  </Dialog>
{/if}

<style>
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
</style>
