<script lang="ts">
  import {
    Contrast, EyeOff, FolderOpen, MessageSquare, Search, Send, Settings, ShieldCheck, SquarePen, ToggleLeft, X,
    type IconNode,
  } from "lucide";
  import { extension } from "../../lib/api/endpoints";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { chats } from "../../lib/state/chats.svelte";
  import { memory } from "../../lib/state/memory.svelte";
  import { projects } from "../../lib/state/projects.svelte";
  import { Resource } from "../../lib/state/resource.svelte";
  import { router } from "../../lib/state/router.svelte";
  import { session } from "../../lib/state/session.svelte";
  import { toasts } from "../../lib/state/toasts.svelte";
  import { tools } from "../../lib/state/tools.svelte";
  import { view } from "../../lib/state/view.svelte";
  import Dialog from "../ui/Dialog.svelte";
  import Icon from "../ui/Icon.svelte";

  interface Entry {
    label: string;
    icon: IconNode;
    run: () => void;
  }

  let { onclose }: { onclose: () => void } = $props();

  const t = $derived(i18n.t);
  let query = $state("");
  let active = $state(0);
  let list: HTMLElement;

  const go = (hash: string) => () => router.go(hash);
  /** Only asked once the palette opens. */
  const editor = new Resource(extension.meta);

  const places = $derived<Entry[]>([
    { label: t.nav.new, icon: SquarePen, run: go("#/") },
    ...(projects.offered ? [{ label: t.nav.projects, icon: FolderOpen, run: go("#/projects") }] : []),
    { label: t.nav.share, icon: Send, run: go("#/share") },
    { label: t.nav.terms, icon: EyeOff, run: go("#/terms") },
    { label: t.palette.toggleView, icon: ToggleLeft, run: () => view.set(!view.veiled) },
    {
      label: t.palette.theme,
      icon: Contrast,
      run: () => {
        const dark = getComputedStyle(document.documentElement).colorScheme === "dark";
        session.setPrefs({ theme: dark ? "light" : "dark" }).catch((error) => toasts.fail(error));
      },
    },
  ]);
  /** The same pages as in the settings and in the administration. */
  const pages = $derived<Entry[]>([
    ...[
      ["general", t.settings.general],
      ...(session.canConnectAccounts ? [["models", t.settings.models]] : []),
      ...(tools.offered?.connectors ? [["connectors", t.connectors.title]] : []),
      ...(memory.offered ? [["memory", t.memory.title]] : []),
      ["coding", t.settings.coding],
      ["activity", t.settings.activity],
      ["keys", t.settings.keys],
      ...(editor.value?.available ? [["editor", t.settings.editor]] : []),
      ["history", t.settings.history],
    ].map(([page, label]) => ({ label: t.palette.within(t.nav.settings, label!), icon: Settings, run: go(`#/settings/${page}`) })),
    ...(session.isAdmin
      ? [
          ["contract", t.admin.contract],
          ["usage", t.admin.usage],
          ["users", t.admin.users],
          ["directory", t.admin.directory],
          ["entities", t.admin.entities],
          ...(projects.offered ? [["projects", t.projects.title]] : []),
          ["tools", t.tools.title],
          ["memory", t.memory.title],
          ["connectors", t.connectors.title],
          ["audit", t.admin.audit],
          ["activity", t.admin.activity],
        ].map(([page, label]) => ({ label: t.palette.within(t.nav.admin, label!), icon: ShieldCheck, run: go(`#/admin/${page}`) }))
      : []),
  ]);

  const fold = (text: string) => text.normalize("NFD").replace(/\p{Diacritic}/gu, "").toLowerCase().trim();
  const matches = (label: string) => fold(query).split(/\s+/).every((word) => fold(label).includes(word));
  const starts = (items: Entry[]) => items.some((entry) => fold(entry.label).startsWith(fold(query)));
  /** What was open lately comes first. Once something is typed, the group with a name that starts this way does. */
  const groups = $derived(
    [
      {
        label: t.palette.conversations,
        items: chats.list
          .filter((item) => matches(item.title))
          .slice(0, query ? 30 : 6)
          .map((item) => ({ label: item.title, icon: MessageSquare, run: go(`#/c/${item.id}`) })),
      },
      {
        label: t.nav.projects,
        items: query
          ? (projects.list ?? [])
              .filter((project) => matches(project.name))
              .slice(0, 10)
              .map((project) => ({ label: project.name, icon: FolderOpen, run: go(`#/projects/${project.id}`) }))
          : [],
      },
      { label: t.palette.actions, items: (query ? [...places, ...pages] : places).filter((entry) => matches(entry.label)) },
    ]
      .filter((group) => group.items.length)
      .sort((a, b) => (query ? Number(starts(b.items)) - Number(starts(a.items)) : 0)),
  );
  const flat = $derived(groups.flatMap((group) => group.items));

  function choose(entry: Entry | undefined) {
    if (!entry) return;
    onclose();
    entry.run();
  }

  function onkeydown(event: KeyboardEvent) {
    const move = { ArrowDown: 1, ArrowUp: -1 }[event.key];
    if (move) {
      event.preventDefault();
      active = (active + move + flat.length) % Math.max(flat.length, 1);
      list.querySelector(`[data-index="${active}"]`)?.scrollIntoView({ block: "nearest" });
    } else if (event.key === "Enter" && !event.isComposing) {
      event.preventDefault();
      choose(flat[active]);
    }
  }
</script>

<Dialog title={t.palette.title} width={620} bare {onclose}>
  <div class="search">
    <Icon of={Search} />
    <!-- svelte-ignore a11y_autofocus -->
    <input
      type="text"
      role="combobox"
      aria-expanded="true"
      aria-controls="palette-list"
      aria-activedescendant={flat.length ? `palette-${active}` : undefined}
      aria-label={t.palette.title}
      placeholder={t.palette.placeholder}
      autocomplete="off"
      spellcheck="false"
      autofocus
      bind:value={() => query, (value) => {
        query = value;
        active = 0;
      }}
      {onkeydown}
    />
    <kbd>{i18n.t.palette.escape}</kbd>
    <button class="icon-btn close" type="button" aria-label={t.common.close} onclick={onclose}><Icon of={X} /></button>
  </div>
  <div class="list" id="palette-list" role="listbox" aria-label={t.palette.title} bind:this={list}>
    {#each groups as group (group.label)}
      <div role="group" aria-label={group.label}>
        <p>{group.label}</p>
        {#each group.items as entry (entry)}
          {@const index = flat.indexOf(entry)}
          <button
            type="button"
            role="option"
            id="palette-{index}"
            data-index={index}
            aria-selected={index === active}
            tabindex="-1"
            onpointermove={() => (active = index)}
            onclick={() => choose(entry)}
          >
            <Icon of={entry.icon} size={17} /><span class="truncate" title={entry.label}>{entry.label}</span>
          </button>
        {/each}
      </div>
    {:else}
      <p class="empty">{t.palette.empty}</p>
    {/each}
  </div>
</Dialog>

<style>
  .search {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 0 18px;
    border-bottom: 1px solid var(--line);
    color: var(--ink-3);
  }
  input {
    flex: 1;
    min-width: 0;
    height: 56px;
    border: 0;
    background: none;
    color: var(--ink);
    font-size: 1rem;
    outline: none;
  }
  kbd {
    padding: 2px 6px;
    border: 1px solid var(--line);
    border-radius: var(--r-small);
    font-family: var(--sans);
    font-size: var(--text-xs);
  }
  .list {
    height: min(420px, 56dvh);
    overflow-y: auto;
    padding: 4px 8px 10px;
  }
  .list p {
    padding: 10px 10px 4px;
    color: var(--ink-3);
    font-size: var(--text-s);
  }
  .empty {
    text-align: center;
  }
  .close {
    display: none;
    margin-right: -10px;
  }
  /* There is no such key on a phone. */
  @media (pointer: coarse) {
    kbd {
      display: none;
    }
    .close {
      display: grid;
    }
  }
  [role="option"] {
    display: flex;
    align-items: center;
    gap: 12px;
    width: 100%;
    min-height: max(40px, var(--control));
    padding: 0 10px;
    border-radius: var(--r-field);
    color: var(--ink-2);
    text-align: left;
  }
  [role="option"][aria-selected="true"] {
    background: var(--press);
    color: var(--ink);
  }
</style>
