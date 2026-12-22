<script lang="ts">
  import { Download } from "lucide";
  import Counts from "../../components/Counts.svelte";
  import Async from "../../components/ui/Async.svelte";
  import Icon from "../../components/ui/Icon.svelte";
  import Page from "../../components/ui/Page.svelte";
  import { admin } from "../../lib/api/endpoints";
  import type { AuditEvent } from "../../lib/api/types";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { Resource } from "../../lib/state/resource.svelte";
  import { saveBlob } from "../../lib/util/browser";
  import { toCsv } from "../../lib/util/csv";
  import { formatDateTime } from "../../lib/util/time";

  const t = $derived(i18n.t.audit);
  const STEP = 100;
  const MAX = 1000;
  let limit = $state(STEP);
  let filter = $state("");
  const list = new Resource(() => admin.audit(limit));

  function exportCsv(events: AuditEvent[]) {
    const rows = events.map((event) => [
      new Date(event.created_at * 1000).toISOString(),
      event.username,
      Object.entries(event.entity_counts)
        .map(([type, count]) => `${type}=${count}`)
        .join(" "),
      event.total_replaced,
    ]);
    const csv = toCsv([["date", "user", "types", "total"], ...rows]);
    saveBlob(new Blob([csv], { type: "text/csv" }), "tokenveil-journal.csv");
  }
</script>

<Page title={t.title} intro={t.intro} wide>
  <Async of={list}>
    {#snippet children(events)}
      {@const shown = events.filter((event) => event.username.toLowerCase().includes(filter.trim().toLowerCase()))}
      {#if events.length}
        <div class="bar">
          <input class="input" type="search" aria-label={t.filter} placeholder={t.filter} bind:value={filter} />
          <button class="btn" type="button" onclick={() => exportCsv(shown)}><Icon of={Download} size={16} />{t.csv}</button>
        </div>
        <div class="table-wrap">
          <table class="table stacks">
            <thead>
              <tr><th>{t.when}</th><th>{t.who}</th><th>{t.what}</th><th class="end">{t.total}</th></tr>
            </thead>
            <tbody>
              {#each shown as event (event.id)}
                <tr>
                  <td class="num when">{formatDateTime(event.created_at)}</td>
                  <td class="first who">{event.username}</td>
                  <td class="full"><Counts counts={event.entity_counts} /></td>
                  <td class="end num redundant">{event.total_replaced}</td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
        {#if events.length >= limit && limit < MAX}
          <div>
            <button
              class="btn"
              type="button"
              onclick={() => {
                limit = Math.min(limit + STEP * 3, MAX);
                void list.load();
              }}>{t.more}</button
            >
          </div>
        {/if}
      {:else}
        <p class="hint">{t.empty}</p>
      {/if}
    {/snippet}
  </Async>
</Page>

<style>
  .bar {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .bar .input {
    flex: 1 1 220px;
    width: auto;
  }
  .when {
    white-space: nowrap;
  }
  .who {
    font-weight: 560;
  }
</style>
