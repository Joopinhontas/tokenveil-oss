<script lang="ts">
  import { Plus, RefreshCw, Trash2 } from "lucide";
  import Async from "../../components/ui/Async.svelte";
  import Confirm from "../../components/ui/Confirm.svelte";
  import Icon from "../../components/ui/Icon.svelte";
  import Menu, { type MenuItem } from "../../components/ui/Menu.svelte";
  import Notice from "../../components/ui/Notice.svelte";
  import Section from "../../components/ui/Section.svelte";
  import Switch from "../../components/ui/Switch.svelte";
  import { termLists } from "../../lib/api/endpoints";
  import type { TermListInfo, TermLists } from "../../lib/api/types";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { Resource } from "../../lib/state/resource.svelte";
  import { toasts } from "../../lib/state/toasts.svelte";
  import { formatDate, formatNumber } from "../../lib/util/time";
  import TermListForm from "./TermListForm.svelte";

  const t = $derived(i18n.t.terms.lists);
  const all = new Resource(termLists.get);
  let editing = $state.raw<TermListInfo | "new" | null>(null);
  let removing = $state.raw<TermListInfo | null>(null);
  let busy = $state(false);

  const actions = (list: TermListInfo): MenuItem[] => [
    { label: t.replace, icon: RefreshCw, onselect: () => (editing = list) },
    { label: i18n.t.common.delete, icon: Trash2, danger: true, onselect: () => (removing = list) },
  ];

  async function choose({ people, groups }: TermLists["directory"], change: { people?: boolean; groups?: boolean }) {
    busy = true;
    try {
      await termLists.directory({ people, groups, ...change });
      toasts.show(i18n.t.common.saved);
    } catch (error) {
      toasts.fail(error);
    } finally {
      await all.load();
      busy = false;
    }
  }
</script>

<Section title={t.title} intro={t.intro}>
  {#snippet action()}
    <button class="btn" type="button" onclick={() => (editing = "new")}><Icon of={Plus} size={16} />{t.add}</button>
  {/snippet}
  <Async of={all}>
    {#snippet children({ lists, directory })}
      {@const on = directory.people || directory.groups}
      <div class="stack">
        {#if lists.length}
          <ul class="lines" role="list">
            {#each lists as list (list.id)}
              {@const isImport = list.kind === "import"}
              <li>
                <div class="grow">
                  <p class="name">{isImport ? list.name : t.directory}</p>
                  <p class="hint">
                    {t.count(formatNumber(list.terms), list.terms > 1)}, {isImport
                      ? t.updated(formatDate(list.updated_at), list.updated_by)
                      : formatDate(list.updated_at)}
                  </p>
                </div>
                {#if isImport}<Menu label="{i18n.t.common.more}, {list.name}" items={actions(list)} />{/if}
              </li>
            {/each}
          </ul>
        {/if}
        <Switch
          label={t.directoryPeople}
          help={directory.available || on ? t.directoryPeopleHelp : t.directoryOff}
          checked={directory.people}
          disabled={busy || (!directory.available && !directory.people)}
          onchange={(people) => void choose(directory, { people })}
        />
        {#if directory.available || on}
          <Switch
            label={t.directoryGroups}
            checked={directory.groups}
            disabled={busy || (!directory.available && !directory.groups)}
            onchange={(groups) => void choose(directory, { groups })}
          />
        {/if}
        {#if on && directory.failure}<Notice>{t.directoryFailure}</Notice>{/if}
      </div>
    {/snippet}
  </Async>
</Section>

{#if editing}
  <TermListForm
    list={editing === "new" ? null : editing}
    onclose={() => (editing = null)}
    onsaved={() => {
      editing = null;
      toasts.show(t.saved);
      void all.load();
    }}
  />
{:else if removing}
  {@const list = removing}
  <Confirm
    title={t.removeConfirm(list.name)}
    help={t.removeHelp}
    onconfirm={async () => {
      await termLists.remove(list.id);
      await all.load();
    }}
    onclose={() => (removing = null)}
  />
{/if}

<style>
  .name {
    font-weight: 560;
    overflow-wrap: anywhere;
  }
</style>
