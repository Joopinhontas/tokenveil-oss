<script lang="ts">
  import { Lock, ShieldCheck, ShieldOff, Trash2, UserCheck } from "lucide";
  import Async from "../../components/ui/Async.svelte";
  import Confirm from "../../components/ui/Confirm.svelte";
  import Icon from "../../components/ui/Icon.svelte";
  import Menu, { type MenuItem } from "../../components/ui/Menu.svelte";
  import Notice from "../../components/ui/Notice.svelte";
  import Page from "../../components/ui/Page.svelte";
  import { admin } from "../../lib/api/endpoints";
  import type { Renewed, User } from "../../lib/api/types";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { Resource } from "../../lib/state/resource.svelte";
  import { session } from "../../lib/state/session.svelte";
  import { toasts } from "../../lib/state/toasts.svelte";
  import { formatDate } from "../../lib/util/time";
  import SamePeople from "./SamePeople.svelte";
  import UserForm from "./UserForm.svelte";

  const t = $derived(i18n.t.users);
  const list = new Resource(admin.users);
  let filter = $state("");
  let adding = $state(false);
  let removing = $state.raw<User | null>(null);
  let renewed = $state.raw<Renewed[]>([]);

  const isRenewed = (user: User): user is Renewed => Boolean(user.new_identifier);
  const isMe = (user: User) => user.username === session.account?.username;

  async function setRole(user: User, role: User["role"]) {
    try {
      await admin.setRole(user.username, role);
      await list.load();
      toasts.show(i18n.t.common.saved);
    } catch (error) {
      toasts.fail(error);
    }
  }

  function actions(user: User): MenuItem[] {
    const same = isRenewed(user) ? [{ label: t.same.one, icon: UserCheck, onselect: () => (renewed = [user]) }] : [];
    return [
      ...same,
      user.role === "admin"
        ? { label: t.makeUser, icon: ShieldOff, onselect: () => void setRole(user, "user") }
        : { label: t.makeAdmin, icon: ShieldCheck, onselect: () => void setRole(user, "admin") },
      { label: i18n.t.common.delete, icon: Trash2, danger: true, onselect: () => (removing = user) },
    ];
  }
</script>

<Page title={t.title} intro={t.intro}>
  {#snippet action()}
    <button class="btn btn-main" type="button" onclick={() => (adding = true)}>{t.add}</button>
  {/snippet}
  <Async of={list}>
    {#snippet children(users)}
      {@const shown = users.filter((user) => user.username.toLowerCase().includes(filter.trim().toLowerCase()))}
      {@const waiting = users.filter(isRenewed)}
      <div class="stack">
        {#if waiting.length}
          <Notice kind="error" title={t.same.notice(waiting.length)}>
            {t.same.noticeHelp}
            {#snippet action()}
              <button class="btn" type="button" onclick={() => (renewed = waiting)}>{t.same.check}</button>
            {/snippet}
          </Notice>
        {/if}
        {#if users.length > 8}
          <input class="input" type="search" aria-label={t.filter} placeholder={t.filter} bind:value={filter} />
        {/if}
        <ul class="lines" role="list">
          {#each shown as user (user.username)}
            <li>
              <div class="grow">
                <p class="name">{user.username}{#if isMe(user)}<span class="tag">{i18n.t.common.you}</span>{/if}</p>
                <p class="hint">{isRenewed(user) ? t.same.state : user.closed ? t.closed[user.closed] : t.since(formatDate(user.created_at))}</p>
              </div>
              {#if user.closed}<span class="tag"><Icon of={Lock} size={12} />{t.closedTag}</span>{/if}
              {#if user.role === "admin"}
                <span class="role"><Icon of={ShieldCheck} size={15} />{t.roles.admin}</span>
              {/if}
              <span class="menu">
                {#if !isMe(user)}<Menu label="{i18n.t.common.more}, {user.username}" items={actions(user)} />{/if}
              </span>
            </li>
          {/each}
        </ul>
      </div>
    {/snippet}
  </Async>
</Page>

{#if adding}
  <UserForm
    onclose={() => (adding = false)}
    oncreated={(name) => {
      adding = false;
      toasts.show(t.created(name));
      void list.load();
    }}
  />
{:else if renewed.length}
  <SamePeople
    users={renewed}
    onclose={() => (renewed = [])}
    ondone={() => {
      renewed = [];
      void list.load();
    }}
  />
{:else if removing}
  {@const user = removing}
  <Confirm
    title={t.removeConfirm(user.username)}
    help={t.removeHelp}
    onconfirm={async () => {
      await admin.removeUser(user.username);
      await list.load();
    }}
    onclose={() => (removing = null)}
  />
{/if}

<style>
  .name {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    font-weight: 580;
    overflow-wrap: anywhere;
  }
  .role {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: var(--text-s);
    font-weight: 560;
  }
  .menu {
    width: var(--control);
  }
</style>
