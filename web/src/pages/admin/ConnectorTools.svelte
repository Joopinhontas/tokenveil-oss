<script lang="ts">
  import { adminConnectors } from "../../lib/api/endpoints";
  import type { AdminConnector, ConnectorTool } from "../../lib/api/types";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { toasts } from "../../lib/state/toasts.svelte";

  /**
   * The tools of a connector, one decision each. What a tool says of itself is written by its
   * server: it is shown as a quotation and decides nothing.
   */
  let { connector, onchanged }: { connector: AdminConnector; onchanged: (connector: AdminConnector) => void } = $props();

  type Decision = "cut" | "asks" | "reads";
  const t = $derived(i18n.t.connectors);
  const id = $props.id();
  const unseen = $derived(connector.tools.filter((tool) => !tool.current));
  const decided = (tool: ConnectorTool): Decision | "" =>
    !tool.current ? "" : !tool.usable ? "cut" : tool.reads ? "reads" : "asks";
  let busy = $state(false);

  async function decide(tools: ConnectorTool[], decision: Decision) {
    busy = true;
    try {
      const usable = decision !== "cut";
      const reviews = tools.map(({ name, digest }) => ({ name, digest, usable, reads: decision === "reads" }));
      onchanged(await adminConnectors.review(connector.id, reviews));
      toasts.show(i18n.t.common.saved);
    } catch (error) {
      toasts.fail(error);
    } finally {
      busy = false;
    }
  }
</script>

{#if unseen.length > 1}
  <div class="row">
    <button class="btn btn-small" type="button" disabled={busy} onclick={() => void decide(unseen, "asks")}>{t.allAsk(unseen.length)}</button>
    <button class="btn btn-small btn-quiet" type="button" disabled={busy} onclick={() => void decide(unseen, "cut")}>{t.allCut}</button>
  </div>
{/if}
<ul class="lines" role="list">
  {#each connector.tools as tool, n (tool.name)}
    {@const fields = Object.keys(tool.input.properties ?? {})}
    {@const more = Object.keys(tool.input).some((word) => word !== "type" && word !== "properties")}
    <li>
      <div class="grow">
        <p class="name" id="{id}-{n}">
          {tool.title}
          {#if !tool.current}<span class="tag new">{tool.known ? t.changed : t.fresh}</span>{/if}
        </p>
        {#if tool.title !== tool.name}<p class="hint code">{tool.name}</p>{/if}
        {#if tool.description}<blockquote>{tool.description}</blockquote>{/if}
        {#if fields.length || more}
          <p class="hint">{t.fields} <span class="code">{fields.join(", ")}</span></p>
          <!-- Whole, as the AI reads it: a service can write orders in the description of a field. -->
          <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
          <pre tabindex="0" aria-label={t.fields}>{JSON.stringify(tool.input, null, 2)}</pre>
        {/if}
        {#if tool.claims_reading !== null}<p class="hint">{tool.claims_reading ? t.claimsReading : t.claimsWriting}</p>{/if}
      </div>
      <select
        class="input"
        aria-labelledby="{id}-{n}"
        disabled={busy}
        value={decided(tool)}
        onchange={(event) => void decide([tool], event.currentTarget.value as Decision)}
      >
        {#if !tool.current}<option value="" disabled>{t.toReview}</option>{/if}
        <option value="cut">{t.cut}</option>
        <option value="asks">{t.asks}</option>
        <option value="reads">{t.reads}</option>
      </select>
    </li>
  {/each}
</ul>

<style>
  .lines > li {
    flex-wrap: wrap;
    align-items: flex-start;
  }
  .lines .grow {
    display: grid;
    flex: 1 1 280px;
    grid-template-columns: minmax(0, 1fr);
    gap: 4px;
    overflow-wrap: anywhere;
  }
  select {
    flex: 0 1 230px;
    width: auto;
    min-width: 190px;
  }
  .name {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    font-weight: 580;
  }
  .new {
    border-color: var(--ink);
    color: var(--ink);
    font-weight: 620;
  }
  blockquote {
    max-height: 140px;
    margin: 0;
    padding-left: 10px;
    overflow: auto;
    border-left: 2px solid var(--line);
    color: var(--ink-2);
    font-size: var(--text-s);
    white-space: pre-wrap;
  }
  pre {
    max-height: 200px;
    margin: 0;
    padding: 8px 10px;
    overflow: auto;
    border-radius: var(--r-field);
    background: var(--sunk);
    color: var(--ink-2);
    font-family: var(--mono);
    font-size: var(--text-s);
    overflow-wrap: anywhere;
    white-space: pre-wrap;
  }
  .code {
    font-family: var(--mono);
  }
</style>
