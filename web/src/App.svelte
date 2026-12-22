<script lang="ts">
  import type { Component } from "svelte";
  import Shell from "./components/shell/Shell.svelte";
  import Logo from "./components/ui/Logo.svelte";
  import Notice from "./components/ui/Notice.svelte";
  import Toasts from "./components/ui/Toasts.svelte";
  import { demo, demoOn } from "./demo/mode";
  import { i18n } from "./lib/i18n/index.svelte";
  import { chats } from "./lib/state/chats.svelte";
  import { projects } from "./lib/state/projects.svelte";
  import { router } from "./lib/state/router.svelte";
  import { session } from "./lib/state/session.svelte";
  import { onbeforeunload } from "./lib/state/unsaved";
  import { whileVisible } from "./lib/util/poll";
  import ChatPage from "./pages/ChatPage.svelte";
  import LoginPage from "./pages/LoginPage.svelte";

  const t = $derived(i18n.t);
  const page = $derived(router.path[0] ?? "");
  /** "#/projects/3/new": a new conversation, placed in that project. */
  const newIn = $derived(page === "projects" && router.path[2] === "new" ? Number(router.path[1]) || null : null);
  /** An old address of a page this server does not offer opens the home page. */
  const offered = $derived(page === "projects" ? projects.offered : true);

  /** Everything but the chat is loaded when it is opened. */
  const lazy: Record<string, () => Promise<{ default: Component }>> = {
    projects: () => import("./pages/ProjectsPage.svelte"),
    share: () => import("./pages/SharePage.svelte"),
    terms: () => import("./pages/TermsPage.svelte"),
    settings: () => import("./pages/settings/SettingsPage.svelte"),
    admin: () => import("./pages/admin/AdminPage.svelte"),
    ...(demo && demoOn ? { demo: demo.page } : {}),
  };
  /** The installation wizard of the demonstration takes the whole window, like the real one. */
  const demoSetup = $derived(demoOn && page === "demo" && router.path[1] === "setup");

  void session.start();
  $effect(() => {
    if (session.phase === "ready") void chats.load();
  });
  // Only projects shared with somebody hold conversations where others write. Alone, the list still
  // changes: from another device, and at midnight, when "today" is another day.
  const together = $derived(Boolean(projects.list?.some((project) => project.shared)));
  $effect(() => {
    if (session.phase === "ready") return whileVisible(() => void chats.refresh(), together ? 30_000 : 600_000);
  });
  $effect(() => {
    document.title = "TokenVeil";
    // A title is a text of the conversation: not before the next person signs in.
    if (page === "c" && session.phase === "ready") document.title = `${(chats.find(Number(router.path[1])) ?? chats.current?.head)?.title ?? t.thread.label} | TokenVeil`;
  });
</script>

<svelte:window {onbeforeunload} />

<!-- The security hatching, shared by every seal. -->
<svg class="defs" width="0" height="0" aria-hidden="true">
  <pattern id="seal-hatch" width="3.6" height="3.6" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
    <rect width="1.2" height="3.6" fill="#fff" fill-opacity="0.6" />
  </pattern>
</svg>

{#if demo && demoOn}
  {#await demo.banner() then { default: Banner }}<Banner />{/await}
{/if}

<div class="app">
  {#if demo && demoSetup && session.phase === "ready"}
    {#await demo.page() then { default: DemoPage }}<DemoPage />{/await}
  {:else if session.phase === "ready"}
    <Shell>
      {#if offered === null}
        <span class="sr-only" role="status">{t.common.loading}</span>
      {:else if page in lazy && offered && !newIn}
        {#key page}
          {#await lazy[page]!() then { default: Page }}
            <div><Page /></div>
          {:catch}
            <div class="center"><Notice kind="error">
                {t.errors.pageFailed}
                <!-- After an update, only a fresh start knows the new files. -->
                {#snippet action()}<button class="btn btn-small" type="button" onclick={() => location.reload()}>{t.common.reload}</button>{/snippet}
              </Notice>
            </div>
          {/await}
        {/key}
      {:else}
        <ChatPage id={page === "c" ? Number(router.path[1]) || 0 : 0} project={newIn} />
      {/if}
    </Shell>
  {:else if session.phase === "login"}
    <LoginPage />
  {:else if session.phase === "setup"}
    {#await import("./pages/setup/SetupPage.svelte") then { default: SetupPage }}<SetupPage />{/await}
  {:else}
    <div class="center boot" class:still={session.phase === "unreachable"}>
      <Logo size={30} word={false} />
      {#if session.phase === "unreachable"}
        <h1>{t.login.unreachable}</h1>
        <p>{t.login.unreachableHelp}</p>
        <button class="btn btn-main" type="button" onclick={() => void session.start()}>{t.common.retry}</button>
      {:else}
        <span class="sr-only" role="status">{t.common.loading}</span>
      {/if}
    </div>
  {/if}
</div>

<Toasts />

<style>
  .defs {
    position: absolute;
  }
  .app {
    flex: 1;
    min-height: 0;
  }
  .center {
    display: grid;
    place-content: center;
    justify-items: center;
    gap: 12px;
    height: 100%;
    padding: 24px;
    text-align: center;
  }
  .boot:not(.still) {
    animation: appear 300ms 400ms both;
  }
  h1 {
    font-size: var(--text-l);
    font-weight: 620;
  }
  p {
    max-width: 40ch;
    color: var(--ink-2);
  }
  @keyframes appear {
    from {
      opacity: 0;
    }
  }
</style>
