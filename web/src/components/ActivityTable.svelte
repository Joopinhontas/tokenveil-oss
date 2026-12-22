<script lang="ts">
  import { Ban, Check } from "lucide";
  import type { GatewayActivity } from "../lib/api/types";
  import { explainCode } from "../lib/i18n/errors";
  import { i18n } from "../lib/i18n/index.svelte";
  import type { Resource } from "../lib/state/resource.svelte";
  import { formatDateTime } from "../lib/util/time";
  import Counts from "./Counts.svelte";
  import Async from "./ui/Async.svelte";
  import Icon from "./ui/Icon.svelte";

  let { list, people = false }: { list: Resource<GatewayActivity[]>; people?: boolean } = $props();

  const t = $derived(i18n.t.activity);
</script>

<Async of={list}>
  {#snippet children(items)}
    {#if items.length}
      <div class="table-wrap">
        <table class="table stacks">
          <thead>
            <tr>
              <th>{t.when}</th>
              {#if people}<th>{t.who}</th>{/if}
              <th>{t.tool}</th>
              <th>{t.model}</th>
              <th>{t.masked}</th>
              <th>{t.result}</th>
            </tr>
          </thead>
          <tbody>
            {#each items as item, index (index)}
              <tr>
                <td class="num nowrap when">{formatDateTime(item.unix_ms / 1000)}</td>
                {#if people}<td class="first strong">{item.user}</td>{/if}
                <td class="nowrap" class:first={!people} class:strong={!people}>{i18n.t.coding.clients[item.client] ?? item.client}</td>
                <td class="nowrap">{item.model}</td>
                <td class="full">
                  {#if Object.keys(item.counts).length}
                    <Counts counts={item.counts} />
                  {:else if item.outcome.status === "sent"}
                    <span class="hint">{t.nothing}</span>
                  {/if}
                </td>
                <td class="full">
                  {#if item.outcome.status === "sent"}
                    <span class="state nowrap"><Icon of={Check} size={14} />{Object.keys(item.counts).length ? t.sent : t.sentPlain}</span>
                  {:else}
                    <span class="state blocked"><Icon of={Ban} size={14} />{t.blocked}</span>
                    {#if explainCode(item.outcome.reason)}
                      <span class="hint">{explainCode(item.outcome.reason)}</span>
                    {:else}
                      <q class="hint" lang="en">{item.outcome.reason}</q>
                    {/if}
                  {/if}
                </td>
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

<style>
  .strong {
    font-weight: 560;
  }
  .nowrap {
    white-space: nowrap;
  }
  .state {
    display: flex;
    align-items: center;
    gap: 6px;
    font-weight: 560;
  }
  .blocked {
    color: var(--bare);
  }
</style>
