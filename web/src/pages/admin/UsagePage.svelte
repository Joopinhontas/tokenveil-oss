<script lang="ts">
  import { Building2, CircleUser, Download } from "lucide";
  import Async from "../../components/ui/Async.svelte";
  import Icon from "../../components/ui/Icon.svelte";
  import Page from "../../components/ui/Page.svelte";
  import Segmented from "../../components/ui/Segmented.svelte";
  import { contract } from "../../lib/api/endpoints";
  import type { UsageGroup, UsageRow } from "../../lib/api/types";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { Resource } from "../../lib/state/resource.svelte";
  import { formatNumber } from "../../lib/util/time";

  const t = $derived(i18n.t.usage);
  const day = (offset: number) => new Date(Date.now() - offset * 86_400_000).toISOString().slice(0, 10);

  let group = $state<UsageGroup>("user");
  let period = $state("30");
  const list = new Resource(async () => (await contract.usage(day(Number(period)), day(0), group)) ?? []);
  const total = (row: UsageRow) => row.input_tokens + row.output_tokens;
  const sum = (rows: UsageRow[], of: (row: UsageRow) => number) => rows.reduce((all, row) => all + of(row), 0);

  function change(next: { group?: UsageGroup; period?: string }) {
    group = next.group ?? group;
    period = next.period ?? period;
    void list.load();
  }
</script>

<Page title={t.title} intro={t.intro} wide>
  {#snippet action()}
    <a class="btn" href={contract.usageCsv(day(Number(period)), day(0), group)} download>
      <Icon of={Download} size={16} />{t.csv}
    </a>
  {/snippet}
  <div class="filters">
    <Segmented
      label={t.by}
      value={group}
      options={(["user", "model", "connection"] as const).map((value) => ({ value, label: `${t.by} ${t.groups[value]}` }))}
      onchange={(value) => change({ group: value })}
    />
    <Segmented
      label={t.period}
      value={period}
      options={["7", "30", "90"].map((value) => ({ value, label: t.periods[value]! }))}
      onchange={(value) => change({ period: value })}
    />
  </div>
  <Async of={list}>
    {#snippet children(rows)}
      {#if rows.length}
        {@const sorted = [...rows].sort((a, b) => total(b) - total(a))}
        {@const max = total(sorted[0]!)}
        <div class="summary">
          <p><b class="num">{formatNumber(sum(rows, total))}</b> {t.unit}</p>
          <p class="legend">
            <span><i class="in"></i>{t.input}</span>
            <span><i class="out"></i>{t.output}</span>
          </p>
        </div>
        <div class="table-wrap">
          <table class="table">
            <thead>
              <tr>
                <th class="first">{t.groups[group]}</th>
                <th class="chart"><span class="sr-only">{t.chart}</span></th>
                <th class="end wide-only">{t.input}</th>
                <th class="end wide-only">{t.output}</th>
                <th class="end">{t.total}</th>
                <th class="end wide-only">{t.requests}</th>
              </tr>
            </thead>
            <tbody>
              {#each sorted as row (row.key + row.source)}
                <tr title="{row.label} : {t.input} {formatNumber(row.input_tokens)}, {t.output} {formatNumber(row.output_tokens)}">
                  <td class="label">
                    {row.label}
                    {#if row.source === "personal"}
                      <span class="hint"><Icon of={CircleUser} size={13} />{t.personal}</span>
                    {:else if group === "connection"}
                      <span class="hint"><Icon of={Building2} size={13} />{i18n.t.composer.company}</span>
                    {/if}
                  </td>
                  <td class="chart" aria-hidden="true">
                    <span class="bar" style:width="{(100 * total(row)) / max}%">
                      <i class="in" style:flex-grow={row.input_tokens}></i>
                      <i class="out" style:flex-grow={row.output_tokens}></i>
                    </span>
                  </td>
                  <td class="end num wide-only">{formatNumber(row.input_tokens)}</td>
                  <td class="end num wide-only">{formatNumber(row.output_tokens)}</td>
                  <td class="end num strong">{formatNumber(total(row))}</td>
                  <td class="end num wide-only">{formatNumber(row.requests)}</td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      {:else}
        <p class="hint">{t.empty}</p>
      {/if}
    {/snippet}
  </Async>
</Page>

<style>
  .filters,
  .summary {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }
  .summary b {
    font-size: var(--text-xl);
    font-stretch: 118%;
    font-weight: 640;
  }
  .legend {
    display: flex;
    gap: 16px;
    font-size: var(--text-s);
  }
  .legend span,
  .label .hint {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .legend i {
    width: 12px;
    height: 12px;
    border-radius: 3px;
  }
  .in {
    background: var(--ink);
  }
  /* The second series is told apart by its outline, not by a hue. */
  .out {
    border: 1.5px solid var(--ink);
  }
  .table {
    font-size: var(--text-ui);
  }
  .table td {
    vertical-align: middle;
  }
  .label {
    max-width: 240px;
    font-weight: 560;
    overflow-wrap: anywhere;
  }
  .label .hint {
    display: flex;
    font-weight: 400;
  }
  .table .chart {
    width: 34%;
    min-width: 110px;
    padding-right: 20px;
  }
  .bar {
    display: flex;
    gap: 2px;
    min-width: 8px;
    height: 14px;
  }
  .bar i {
    flex: 1 1 0;
    min-width: 3px;
  }
  .bar .out {
    border-radius: 0 4px 4px 0;
  }
  .first::first-letter {
    text-transform: uppercase;
  }
  .strong {
    font-weight: 620;
  }
  @media (max-width: 760px) {
    .wide-only {
      display: none;
    }
  }
</style>
