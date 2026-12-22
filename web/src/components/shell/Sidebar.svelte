<script lang="ts">
  import { EyeOff, FlaskConical, FolderOpen, LogOut, Search, Send, Settings, ShieldCheck, SquarePen, Star, X } from "lucide";
  import { demo } from "../../demo/mode";
  import type { Conversation } from "../../lib/api/types";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { chats } from "../../lib/state/chats.svelte";
  import { projects } from "../../lib/state/projects.svelte";
  import { router } from "../../lib/state/router.svelte";
  import { session } from "../../lib/state/session.svelte";
  import { isMac } from "../../lib/util/browser";
  import { periodOf } from "../../lib/util/time";
  import Icon from "../ui/Icon.svelte";
  import Logo from "../ui/Logo.svelte";
  import Menu from "../ui/Menu.svelte";
  import Unread from "../ui/Unread.svelte";

  let { onsearch, onclose }: { onsearch: () => void; onclose?: () => void } = $props();

  const t = $derived(i18n.t.nav);
  const page = $derived(router.path[0] ?? "");
  const openId = $derived(page === "c" ? Number(router.path[1]) : null);

  const groups = $derived.by(() => {
    const result: { label: string; items: Conversation[] }[] = [
      { label: t.favorites, items: [] },
      { label: t.today, items: [] },
      { label: t.week, items: [] },
      { label: t.older, items: [] },
    ];
    const index = { today: 1, week: 2, older: 3 };
    for (const item of chats.list) result[item.favorite ? 0 : index[periodOf(item.created_at)]]!.items.push(item);
    return result.filter((group) => group.items.length);
  });

  let list: HTMLElement;
  // Opened from a search or a link, it may be far down the list.
  $effect(() => {
    if (!openId || chats.state !== "ready") return;
    const row = list.querySelector('[aria-current="page"]');
    if (!row) return;
    const { top, bottom } = row.getBoundingClientRect();
    const frame = list.getBoundingClientRect();
    if (top < frame.top || bottom > frame.bottom) list.scrollTop += top - frame.top - frame.height / 2;
  });

  const starred = $derived((projects.list ?? []).filter((project) => project.starred && !project.archived));

  const links = $derived([
    ...(projects.offered ? [{ href: "#/projects", page: "projects", label: t.projects, icon: FolderOpen }] : []),
    { href: "#/share", page: "share", label: t.share, icon: Send },
    { href: "#/terms", page: "terms", label: t.terms, icon: EyeOff },
  ]);
</script>

<nav aria-label={t.label}>
  <div class="top">
    <a class="brand" href="#/" aria-label="TokenVeil"><Logo /></a>
    {#if onclose}
      <button class="icon-btn" type="button" aria-label={t.close} onclick={onclose}><Icon of={X} /></button>
    {/if}
  </div>

  <div class="links">
    <a href="#/" class:on={page === ""} aria-current={page === "" ? "page" : undefined}>
      <Icon of={SquarePen} size={17} />{t.new}
    </a>
    <button type="button" onclick={onsearch}>
      <Icon of={Search} size={17} />{t.search}<kbd>{isMac ? "⌘K" : "Ctrl K"}</kbd>
    </button>
    {#each links as link (link.href)}
      <a href={link.href} class:on={page === link.page} aria-current={page === link.page ? "page" : undefined}>
        <Icon of={link.icon} size={17} />{link.label}
      </a>
    {/each}
  </div>

  <div class="list" bind:this={list}>
    {#if chats.state === "failed"}
      <p class="note">{t.failed} <button type="button" onclick={() => void chats.load()}>{i18n.t.common.retry}</button></p>
    {:else if chats.state === "ready" && !chats.list.length}
      <p class="note">{t.empty}</p>
    {/if}
    {#if starred.length}
      <h2><Icon of={Star} size={12} />{t.projectsStarred}</h2>
      <ul role="list">
        {#each starred as project (project.id)}
          {@const here = page === "projects" && router.path[1] === String(project.id)}
          <li>
            <a href="#/projects/{project.id}" class="truncate" class:on={here} aria-current={here ? "page" : undefined} title={project.name}
              >{project.name}</a
            >
          </li>
        {/each}
      </ul>
    {/if}
    {#each groups as group (group.label)}
      <h2>{#if group.label === t.favorites}<Icon of={Star} size={12} />{/if}{group.label}</h2>
      <ul role="list">
        {#each group.items as item (item.id)}
          <li>
            <a
              href="#/c/{item.id}"
              class="truncate"
              class:on={item.id === openId}
              aria-current={item.id === openId ? "page" : undefined}
              title={item.title}
              >{#if item.unread && item.id !== openId}<Unread />{/if}{item.title}</a
            >
          </li>
        {/each}
      </ul>
    {/each}
  </div>

  <div class="foot">
    <Menu
      label={t.account}
      triggerClass="account"
      items={[
        { label: t.settings, icon: Settings, onselect: () => router.go("#/settings") },
        ...(session.isAdmin ? [{ label: t.admin, icon: ShieldCheck, onselect: () => router.go("#/admin") }] : []),
        ...(demo ? [{ label: i18n.t.setup.demoTitle, icon: FlaskConical, onselect: () => router.go("#/demo") }] : []),
        { label: t.logout, icon: LogOut, onselect: () => void session.logout() },
      ]}
    >
      {#snippet trigger()}
        <span class="initial" aria-hidden="true">{session.displayName.charAt(0).toUpperCase()}</span>
        <span class="truncate">{session.displayName}</span>
      {/snippet}
    </Menu>
  </div>
</nav>

<style>
  nav {
    display: flex;
    flex-direction: column;
    height: 100%;
    padding: 0 8px;
  }
  .top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    min-height: 64px;
    padding-left: 10px;
  }
  .brand {
    border-radius: 4px;
    text-decoration: none;
  }
  .links a,
  .links button,
  .list a,
  .foot :global(.account) {
    display: flex;
    align-items: center;
    gap: 11px;
    width: 100%;
    min-height: var(--control);
    padding: 0 10px;
    border-radius: var(--r-field);
    color: var(--ink-2);
    text-align: left;
    text-decoration: none;
  }
  .links :is(a, button) {
    font-weight: 540;
  }
  .links :is(a, button):hover,
  .list a:hover,
  .foot :global(.account:hover) {
    background: var(--hover);
    color: var(--ink);
  }
  .links .on,
  .list .on {
    background: var(--press);
    color: var(--ink);
    font-weight: 600;
  }
  kbd {
    margin-left: auto;
    color: var(--ink-3);
    font-family: var(--sans);
    font-size: var(--text-xs);
  }
  @media (pointer: coarse) {
    kbd {
      display: none;
    }
  }
  .list {
    flex: 1;
    min-height: 0;
    margin: 10px -8px 0;
    padding: 0 8px 12px;
    overflow-y: auto;
    overscroll-behavior: contain;
    scrollbar-width: thin;
  }
  h2 {
    display: flex;
    align-items: center;
    gap: 5px;
    padding: 14px 10px 5px;
    color: var(--ink-3);
    font-size: var(--text-xs);
    font-weight: 560;
  }
  .list a {
    display: block;
    min-height: 0;
    padding: 7px 10px;
    font-size: var(--text-s);
  }
  @media (pointer: coarse) {
    .list a {
      padding: 12px 10px;
    }
  }
  .note {
    padding: 14px 10px;
    color: var(--ink-3);
    font-size: var(--text-s);
    text-wrap: pretty;
  }
  .note button {
    text-decoration: underline;
  }
  .foot {
    padding: 8px 0 calc(10px + env(safe-area-inset-bottom));
  }
  .foot :global(.account) {
    min-height: 44px;
    color: var(--ink);
    font-weight: 560;
  }
  .initial {
    display: grid;
    flex: none;
    place-items: center;
    width: 30px;
    height: 24px;
    margin-left: -3px;
    background: var(--ink);
    clip-path: polygon(6px 0, calc(100% - 6px) 0, 100% 50%, calc(100% - 6px) 100%, 6px 100%, 0 50%);
    color: var(--on-ink);
    font-size: var(--text-s);
    font-weight: 680;
  }
</style>
