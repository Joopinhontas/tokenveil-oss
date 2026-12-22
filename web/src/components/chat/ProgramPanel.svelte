<script lang="ts">
  import { Square, SquareTerminal } from "lucide";
  import { i18n } from "../../lib/i18n/index.svelte";
  import type { Program } from "../../lib/state/programs.svelte";
  import Icon from "../ui/Icon.svelte";

  /** A program of this page while it waits for an answer, then runs. */
  let { program }: { program: Program } = $props();

  const t = $derived(i18n.t.tools);
</script>

<div class="program" role="group" aria-label={t.askTitle}>
  {#if program.phase === "asking"}
    <p class="title"><Icon of={SquareTerminal} size={16} />{t.askTitle}</p>
    <p class="hint">{t.askHelp}</p>
  {:else}
    <p class="title">
      <Icon of={SquareTerminal} size={16} />{program.phase === "starting" ? t.starting : t.codeRunning}
    </p>
  {/if}
  <!-- Long programs scroll, and a keyboard must reach them. -->
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <pre tabindex="0" aria-label={t.program}>{program.step.input}</pre>
  <div class="row">
    {#if program.phase === "asking"}
      <button class="btn btn-main" type="button" onclick={() => void program.run()}>{t.run}</button>
      <button class="btn" type="button" onclick={() => void program.run(true)}>{t.runAlways}</button>
      <button class="btn btn-quiet" type="button" onclick={() => void program.refuse()}>{t.refuse}</button>
    {:else}
      <button class="btn" type="button" onclick={() => void program.stop()}><Icon of={Square} size={13} />{t.stop}</button>
    {/if}
  </div>
</div>

<style>
  .program {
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
  pre {
    max-height: 300px;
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
