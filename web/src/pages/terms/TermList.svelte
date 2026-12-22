<script lang="ts">
  import { Lock, LockOpen, Trash2, User, Users } from "lucide";
  import Async from "../../components/ui/Async.svelte";
  import Confirm from "../../components/ui/Confirm.svelte";
  import Icon from "../../components/ui/Icon.svelte";
  import Menu, { type MenuItem } from "../../components/ui/Menu.svelte";
  import { terms } from "../../lib/api/endpoints";
  import type { Term } from "../../lib/api/types";
  import { i18n } from "../../lib/i18n/index.svelte";
  import type { Resource } from "../../lib/state/resource.svelte";
  import { session } from "../../lib/state/session.svelte";
  import { toasts } from "../../lib/state/toasts.svelte";

  let { list }: { list: Resource<Term[]> } = $props();

  const t = $derived(i18n.t.terms);
  let filter = $state("");
  let removing = $state.raw<Term | null>(null);

  const matches = (term: Term) => `${term.term} ${term.label}`.toLowerCase().includes(filter.trim().toLowerCase());

  const then = (action: () => Promise<unknown>) => () =>
    void action().then(
      () => list.load(),
      (error) => toasts.fail(error),
    );

  function actions(term: Term): MenuItem[] {
    const remove = { label: i18n.t.common.delete, icon: Trash2, danger: true, onselect: () => (removing = term) };
    if (!session.isAdmin) return term.locked ? [] : [remove];
    return [
      {
        label: term.locked ? t.unlockAction : t.lockAction,
        icon: term.locked ? LockOpen : Lock,
        onselect: then(() => terms.setLocked([term.id], !term.locked)),
      },
      term.scope_username
        ? { label: t.deployAll, icon: Users, onselect: then(() => terms.deploy(term.id, "all")) }
        : {
            label: t.deployCreator(term.created_by ?? ""),
            icon: User,
            onselect: then(() => terms.deploy(term.id, "creator")),
          },
      remove,
    ];
  }

  function scope(term: Term): string {
    if (!term.scope_username) return t.forAll;
    return term.scope_username === session.account?.username ? t.forMe : t.onlyFor(term.scope_username);
  }
</script>

<Async of={list}>
  {#snippet children(all)}
    {@const shown = all.filter(matches)}
    <div>
      {#if all.length > 8}
        <input class="input filter" type="search" aria-label={t.search} placeholder={t.search} bind:value={filter} />
      {/if}
      {#if !all.length}
        <p class="hint">{t.empty}</p>
      {:else if !shown.length}
        <p class="hint">{t.noMatch}</p>
      {:else}
        <ul class="lines" role="list">
          {#each shown as term (term.id)}
            {@const items = actions(term)}
            <li>
              <div class="grow">
                <p class="name" class:mono={term.is_regex}>{term.term}</p>
                <p class="hint">{i18n.type(term.label)}, {scope(term)}</p>
              </div>
              {#if term.is_regex}<span class="tag">{t.isRegex}</span>{/if}
              {#if term.locked}<span class="tag"><Icon of={Lock} size={12} />{t.locked}</span>{/if}
              {#if items.length}<Menu label="{i18n.t.common.more}, {term.term}" {items} />{/if}
            </li>
          {/each}
        </ul>
      {/if}
    </div>
  {/snippet}
</Async>

{#if removing}
  {@const term = removing}
  <Confirm
    title={t.removeConfirm}
    help={t.removeHelp(term.term)}
    onconfirm={async () => {
      await terms.remove(term.id);
      await list.load();
    }}
    onclose={() => (removing = null)}
  />
{/if}

<style>
  .filter {
    margin-bottom: 14px;
  }
  .name {
    font-weight: 560;
    overflow-wrap: anywhere;
  }
</style>
