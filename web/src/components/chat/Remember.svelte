<script lang="ts">
  import { BookmarkPlus, ChevronDown } from "lucide";
  import type { MemoryLine } from "../../lib/api/types";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { memory } from "../../lib/state/memory.svelte";
  import { toasts } from "../../lib/state/toasts.svelte";
  import Icon from "../ui/Icon.svelte";

  /** What could be remembered. One quiet line, that waits for as long as the person wants. */
  let { lines }: { lines: readonly MemoryLine[] } = $props();

  const t = $derived(i18n.t.memory);
  const id = $props.id();
  let open = $state(false);
  let busy = $state(false);

  async function answer(kept: boolean, answered: readonly MemoryLine[]) {
    busy = true;
    const ids = answered.map((line) => line.id);
    try {
      await memory.answer(kept ? { keep: ids } : { drop: ids });
    } catch (error) {
      toasts.fail(error);
    } finally {
      busy = false;
    }
  }
</script>

{#snippet choice(line: MemoryLine)}
  <span class="text">{line.text}</span>
  <span class="do">
    <button class="btn btn-small" type="button" disabled={busy} aria-label={t.keepOne(line.text)} onclick={() => void answer(true, [line])}>{t.keep}</button>
    <button class="btn btn-quiet btn-small" type="button" disabled={busy} aria-label={t.dropOne(line.text)} onclick={() => void answer(false, [line])}>{t.drop}</button>
  </span>
{/snippet}

<section class="remember" aria-label={t.toAnswer(lines.length)}>
  {#if lines.length === 1}
    <p class="title"><Icon of={BookmarkPlus} size={15} />{t.toAnswer(1)}</p>
    <div class="line">{@render choice(lines[0]!)}</div>
  {:else}
    <button class="title" type="button" aria-expanded={open} aria-controls={open ? id : undefined} onclick={() => (open = !open)}>
      <Icon of={BookmarkPlus} size={15} />{t.toAnswer(lines.length)}
      <span class="arrow" class:open><Icon of={ChevronDown} size={15} /></span>
    </button>
    {#if open}
      <ul {id} role="list">
        {#each lines as line (line.id)}<li class="line">{@render choice(line)}</li>{/each}
      </ul>
      <div class="all">
        <button class="btn btn-small" type="button" disabled={busy} onclick={() => void answer(true, lines)}>{t.keepAll}</button>
        <button class="btn btn-quiet btn-small" type="button" disabled={busy} onclick={() => void answer(false, lines)}>{t.dropAll}</button>
      </div>
    {/if}
  {/if}
</section>

<style>
  .remember {
    margin-bottom: 8px;
    padding: 4px 6px 4px 12px;
    border: 1px solid var(--line);
    border-radius: var(--r-panel);
    background: var(--raised);
    font-size: var(--text-s);
  }
  .title {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    min-height: 32px;
    color: var(--ink-2);
    font-weight: 580;
    text-align: left;
  }
  .arrow {
    display: inline-flex;
    margin-left: auto;
    padding-right: 6px;
    transition: transform var(--fast) var(--ease);
  }
  .arrow.open {
    transform: rotate(180deg);
  }
  ul {
    max-height: min(34vh, 260px);
    padding: 0;
    overflow-y: auto;
    list-style: none;
  }
  .line {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 12px;
    padding: 4px 0;
  }
  li.line {
    border-top: 1px solid var(--line);
  }
  .text {
    flex: 1 1 240px;
    min-width: 0;
    font-size: var(--text-ui);
    overflow-wrap: anywhere;
  }
  .do,
  .all {
    display: flex;
    gap: 4px;
  }
  .all {
    justify-content: flex-end;
    padding: 6px 0 2px;
    border-top: 1px solid var(--line);
  }
  @media (pointer: coarse) {
    .title {
      min-height: 44px;
    }
  }
</style>
