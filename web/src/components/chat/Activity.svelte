<script lang="ts">
  import { Square } from "lucide";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { session } from "../../lib/state/session.svelte";
  import type { Thread } from "../../lib/state/thread.svelte";
  import { toasts } from "../../lib/state/toasts.svelte";
  import Icon from "../ui/Icon.svelte";

  /** What happens right now, and the way to stop it. */
  let { thread }: { thread: Thread } = $props();

  const t = $derived(i18n.t.together);
  const mine = $derived(!thread.live || session.isMe(thread.asker));
  const text = $derived(
    thread.offline
      ? t.offline
      : thread.busy
        ? mine
          ? i18n.t.thread.writing
          : t.replying(thread.asker)
        : thread.typing.length
          ? t.typing(thread.typing)
          : "",
  );

  function stop() {
    thread.stop().catch((error) => toasts.fail(error));
  }
</script>

<div class="activity">
  <span class="truncate">{text}</span>
  {#if thread.busy && !thread.offline && (mine || thread.head?.keeper)}
    <button class="btn btn-small" type="button" onclick={stop}><Icon of={Square} size={13} />{t.stop}</button>
  {/if}
</div>

<style>
  /* Always there, so that nothing moves when somebody starts writing. */
  .activity {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    min-height: 34px;
    padding: 0 4px 4px 6px;
    color: var(--ink-2);
    font-size: var(--text-s);
  }
</style>
