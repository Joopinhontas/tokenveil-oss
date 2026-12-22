<script lang="ts">
  import { Globe, Plug, Send } from "lucide";
  import { i18n } from "../../lib/i18n/index.svelte";
  import type { Consent } from "../../lib/state/programs.svelte";
  import Icon from "../ui/Icon.svelte";

  /** The very words that would leave, and where to, while they wait for a yes. */
  let { consent }: { consent: Consent } = $props();

  const t = $derived(i18n.t.tools);
  const step = $derived(consent.step);
  const via = $derived(step.via);
  const leaves = $derived(step.leaves ?? step.input_anonymized);
  const title = $derived(via ? t.sendTitle(via.name) : t.sendSearch);
</script>

<div class="consent" role="group" aria-label={title}>
  <p class="title"><Icon of={via ? Plug : Globe} size={16} />{title}</p>
  {#if via}
    <!-- The name of the tool is written by its server: it stands apart from the sentences of the page. -->
    <dl>
      <dt>{t.sendTool}</dt>
      <dd>{via.title}</dd>
      <dt>{t.sendTo}</dt>
      <dd>{via.host}</dd>
    </dl>
  {/if}
  <p class="hint">{via && !via.reads ? t.sendMayChange : t.sendCarries}</p>
  <div class="block">
    <p class="hint">{via?.real_values ? t.sendReal : t.sendExact}</p>
    <!-- Long texts scroll, and a keyboard must reach them. -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <pre tabindex="0" aria-label={t.sendExact}>{leaves}</pre>
  </div>
  {#if leaves !== step.input}
    <div class="block">
      <p class="hint">{t.sendMeans}</p>
      <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
      <pre tabindex="0" aria-label={t.sendMeans}>{step.input}</pre>
    </div>
  {/if}
  <div class="row">
    <button class="btn btn-main" type="button" disabled={consent.sending} onclick={() => void consent.allow()}>
      <Icon of={Send} size={14} />{t.send}
    </button>
    <button class="btn" type="button" disabled={consent.sending} onclick={() => void consent.refuse()}>{t.refuse}</button>
  </div>
</div>

<style>
  .consent {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 10px;
    padding: 14px 16px;
    border: 1px solid var(--edge);
    border-radius: var(--r-panel);
    background: var(--raised);
    font-size: var(--text-ui);
  }
  .title {
    display: flex;
    align-items: center;
    gap: 8px;
    font-weight: 620;
  }
  dl {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    gap: 2px 12px;
    margin: 0;
  }
  dt {
    color: var(--ink-2);
  }
  dd {
    margin: 0;
    font-weight: 580;
    overflow-wrap: anywhere;
  }
  .block {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 4px;
  }
  pre {
    max-height: 260px;
    margin: 0;
    padding: 10px 12px;
    overflow: auto;
    border-radius: var(--r-field);
    background: var(--sunk);
    font-family: var(--mono);
    font-size: var(--text-s);
    line-height: 1.6;
    overflow-wrap: anywhere;
    white-space: pre-wrap;
  }
</style>
