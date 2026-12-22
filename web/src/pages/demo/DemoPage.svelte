<script lang="ts">
  import { onDestroy, untrack } from "svelte";
  import Page from "../../components/ui/Page.svelte";
  import { setFresh } from "../../demo/server";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { router } from "../../lib/state/router.svelte";
  import { session } from "../../lib/state/session.svelte";
  import SetupPage from "../setup/SetupPage.svelte";

  const t = $derived(i18n.t.setup);
  const LINKS = {
    setup: "#/demo/setup",
    chat: "#/",
    projects: "#/projects",
    memory: "#/settings/memory",
    connectors: "#/admin/connectors",
    contract: "#/admin/contract",
    usage: "#/admin/usage",
    signin: "#/admin/directory",
    coding: "#/settings/coding",
    activity: "#/admin/activity",
  } as const;
  const wizard = $derived(router.path[1] === "setup");

  $effect.pre(() => {
    const fresh = wizard;
    untrack(() => setFresh(fresh));
  });
  onDestroy(() => {
    setFresh(false);
    void session.refreshAccount();
  });
</script>

{#if wizard}
  <SetupPage onfinish={() => router.go("#/demo")} />
{:else}
  <Page title={t.demoTitle} intro={t.demoIntro}>
    <ul class="lines" role="list">
      {#each Object.entries(LINKS) as [key, href] (key)}
        <li>
          <div>
            <a {href}>{t.demoPages[key as keyof typeof LINKS]}</a>
            <p class="hint">{t.demoPagesHelp[key as keyof typeof LINKS]}</p>
          </div>
        </li>
      {/each}
    </ul>
  </Page>
{/if}

<style>
  a {
    font-weight: 600;
  }
</style>
