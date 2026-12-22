<script lang="ts">
  import { Lock, Users } from "lucide";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { chats } from "../../lib/state/chats.svelte";
  import Confirm from "../ui/Confirm.svelte";
  import Icon from "../ui/Icon.svelte";

  /** Opens a conversation to the members of its project, or closes it. Also says which one it is. */
  let { id, shared, keeper }: { id: number; shared: boolean; keeper: boolean } = $props();

  const t = $derived(i18n.t.together);
  const label = $derived(shared ? t.isOpen : t.open);
  let asking = $state(false);
</script>

{#if keeper}
  <button class="btn btn-small" type="button" aria-label={label} title={label} onclick={() => (asking = true)}>
    <Icon of={shared ? Users : Lock} size={15} /><span class="label">{shared ? t.isOpenShort : t.openShort}</span>
  </button>
{:else}
  <span class="state" title={label}><Icon of={Users} size={15} /><span class="label">{t.isOpenShort}</span><span class="sr-only">{label}</span></span>
{/if}

{#if asking}
  <Confirm
    title={shared ? t.closeConfirm : t.openConfirm}
    help={shared ? t.closeHelp : t.openHelp}
    action={shared ? t.close : t.openAction}
    danger={false}
    onconfirm={() => chats.share(id, !shared)}
    onclose={() => (asking = false)}
  />
{/if}

<style>
  .state {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 0 6px;
    color: var(--ink-2);
    font-size: var(--text-s);
    white-space: nowrap;
  }
  @media (max-width: 760px) {
    .label {
      display: none;
    }
  }
</style>
