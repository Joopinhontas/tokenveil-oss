<script lang="ts">
  import Page from "../components/ui/Page.svelte";
  import { i18n } from "../lib/i18n/index.svelte";
  import { router } from "../lib/state/router.svelte";
  import RoundTrip from "./share/RoundTrip.svelte";
  import ShareHistory from "./share/ShareHistory.svelte";

  const t = $derived(i18n.t.share);
  const earlier = $derived(router.path[1] === "history");
</script>

{#if earlier}
  <Page title={t.history} intro={t.historyIntro}>
    {#snippet action()}<a class="btn" href="#/share">{t.back}</a>{/snippet}
    <ShareHistory />
  </Page>
{:else}
  <Page title={t.title} intro={t.intro}>
    {#snippet action()}<a class="btn" href="#/share/history">{t.history}</a>{/snippet}
    <RoundTrip />
  </Page>
{/if}
