<script lang="ts">
  import { i18n } from "../../lib/i18n/index.svelte";
  import { sentText, type Message } from "../../lib/state/thread.svelte";
  import { pairsOf } from "../../lib/tokens/align";
  import { familyOf } from "../../lib/tokens/families";
  import { parseMasked, tokenType } from "../../lib/tokens/parse";
  import CopyButton from "../ui/CopyButton.svelte";
  import Veiled from "./Veiled.svelte";

  /** The proof: the exact text that left, and the value behind each token. */
  let { message }: { message: Message } = $props();

  const t = $derived(i18n.t.inspector);
  const sent = $derived(sentText(message));
  const parts = $derived(parseMasked(sent));
  const values = $derived(
    new Map([...pairsOf(message.segments), ...(message.authorMasked ? [[message.authorMasked, message.author] as const] : [])]),
  );
  const tokens = $derived([...new Set(parts.flatMap((part) => (part.kind === "token" ? [part.token] : [])))]);
  const help = $derived(
    message.role === "assistant" ? t.receivedHelp : message.inClear ? t.bareHelp : t.sentHelp,
  );
</script>

<div class="inspector">
  <p class="help">{help}</p>
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <pre tabindex="0">{#each parts as part, index (index)}{#if part.kind === "text"}{part.text}{:else}<mark
          data-family={familyOf(tokenType(part.token))}>{part.raw}</mark
        >{/if}{/each}</pre>
  <CopyButton text={sent} label={t.copy} />

  {#if tokens.length}
    <div class="values">
      <h3>{t.values}</h3>
      <ul role="list">
        {#each tokens as token (token)}
          <li>
            <span class="token"><Veiled text={token} /></span>
            <span class="value" class:lost={!values.has(token)}>{values.get(token) ?? t.lost}</span>
            <span class="type">{i18n.type(tokenType(token))}</span>
          </li>
        {/each}
      </ul>
    </div>
  {:else}
    <p class="help">{t.none}</p>
  {/if}
</div>

<style>
  .inspector {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 14px;
    justify-items: start;
  }
  .help {
    color: var(--ink-2);
    text-wrap: pretty;
  }
  pre {
    width: 100%;
    max-height: 38vh;
    overflow: auto;
    padding: 14px;
    border: 1px solid var(--veil-line);
    border-radius: var(--r-panel);
    background: var(--veiled);
    font-size: var(--text-s);
    line-height: 1.65;
    overflow-wrap: anywhere;
    white-space: pre-wrap;
  }
  mark {
    background: none;
    color: var(--veil);
    font-weight: 700;
  }
  .values {
    width: 100%;
  }
  h3 {
    margin: 8px 0 8px;
    font-weight: 620;
  }
  li {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: 2px 12px;
    padding: 10px 0;
    border-top: 1px solid var(--line);
  }
  .token {
    min-width: 0;
    overflow: hidden;
  }
  .type {
    grid-area: 1 / 2;
    color: var(--ink-3);
    font-size: var(--text-s);
    text-align: right;
  }
  .value {
    grid-column: 1 / -1;
    overflow-wrap: anywhere;
    white-space: pre-wrap;
  }
  .lost {
    color: var(--ink-3);
  }
</style>
