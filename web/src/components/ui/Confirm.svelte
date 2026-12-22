<script lang="ts">
  import type { Snippet } from "svelte";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { toasts } from "../../lib/state/toasts.svelte";
  import Dialog from "./Dialog.svelte";

  let {
    title,
    help,
    action,
    danger = true,
    onconfirm,
    onclose,
    children,
  }: {
    title: string;
    help: string;
    action?: string;
    danger?: boolean;
    onconfirm: () => Promise<void> | void;
    onclose: () => void;
    /** Something more to choose. */
    children?: Snippet;
  } = $props();

  let busy = $state(false);

  async function confirm() {
    busy = true;
    try {
      await onconfirm();
      onclose();
    } catch (error) {
      toasts.fail(error);
    } finally {
      busy = false;
    }
  }
</script>

<Dialog {title} {onclose}>
  <p class="help">{help}</p>
  {@render children?.()}
  <div class="actions">
    <button class="btn" type="button" onclick={onclose}>{i18n.t.common.cancel}</button>
    <button class="btn {danger ? "btn-danger" : "btn-main"}" type="button" disabled={busy} onclick={confirm}>
      {action ?? i18n.t.common.delete}
    </button>
  </div>
</Dialog>

<style>
  .help {
    color: var(--ink-2);
    text-wrap: pretty;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
</style>
