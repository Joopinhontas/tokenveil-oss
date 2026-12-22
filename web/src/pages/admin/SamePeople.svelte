<script lang="ts">
  import Dialog from "../../components/ui/Dialog.svelte";
  import { admin } from "../../lib/api/endpoints";
  import type { Renewed } from "../../lib/api/types";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { toasts } from "../../lib/state/toasts.svelte";

  let { users, onclose, ondone }: { users: Renewed[]; onclose: () => void; ondone: () => void } = $props();

  const t = $derived(i18n.t.users.same);
  // Whoever had left before is not proposed: the name may belong to a newcomer.
  let chosen = $state(initial());
  let busy = $state(false);

  function initial(): string[] {
    return users.filter((user) => !user.new_identifier.closed_before).map((user) => user.username);
  }

  async function confirm() {
    busy = true;
    try {
      const people = users.filter((user) => chosen.includes(user.username));
      await admin.samePeople(people.map((user) => ({ username: user.username, id: user.new_identifier.id })));
      toasts.show(t.done(people.length));
      ondone();
    } catch (error) {
      toasts.fail(error);
    } finally {
      busy = false;
    }
  }
</script>

<Dialog title={t.title} {onclose}>
  <p class="help">{t.help}</p>
  {#if users.length > 1}
    <label class="check">
      <input
        type="checkbox"
        checked={chosen.length === users.length}
        indeterminate={chosen.length > 0 && chosen.length < users.length}
        onchange={(event) => (chosen = event.currentTarget.checked ? users.map((user) => user.username) : [])}
      />
      {t.all}
    </label>
  {/if}
  <ul class="lines" role="list">
    {#each users as user (user.username)}
      <li>
        <label class="check grow">
          <input type="checkbox" value={user.username} bind:group={chosen} />
          <span>
            <strong>{user.username}</strong>
            {#if user.new_identifier.closed_before}<span class="hint">{t.closedBefore}</span>{/if}
          </span>
        </label>
      </li>
    {/each}
  </ul>
  <p class="hint">{t.otherwise}</p>
  <div class="actions">
    <button class="btn" type="button" onclick={onclose}>{i18n.t.common.cancel}</button>
    <button class="btn btn-main" type="button" disabled={busy || !chosen.length} onclick={confirm}>
      {t.confirm(chosen.length)}
    </button>
  </div>
</Dialog>

<style>
  .help {
    color: var(--ink-2);
    text-wrap: pretty;
  }
  strong {
    display: block;
    font-weight: 560;
    overflow-wrap: anywhere;
  }
  .lines {
    max-height: 320px;
    overflow: auto;
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 8px;
  }
</style>
