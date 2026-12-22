<script lang="ts">
  import { Globe, LoaderCircle, Plug, SquareTerminal, TriangleAlert } from "lucide";
  import type { ToolStep } from "../../lib/api/types";
  import { explainCode } from "../../lib/i18n/errors";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { Consent, type Program } from "../../lib/state/programs.svelte";
  import { paired } from "../../lib/state/thread.svelte";
  import Icon from "../ui/Icon.svelte";
  import ConsentPanel from "./ConsentPanel.svelte";
  import MadeFiles from "./MadeFiles.svelte";
  import { plain } from "./plain";
  import ProgramPanel from "./ProgramPanel.svelte";

  /** What the AI asked of the tools for one reply: what left, and what came back. */
  let { steps, programs }: { steps: readonly ToolStep[]; programs: ReadonlyMap<number, Program | Consent> } = $props();

  const t = $derived(i18n.t.tools);
  const none = new Map<string, string>();
  const KEPT = new Set([
    ...["refused", "closed", "disguised", "connector_closed", "connector_tool_changed"],
    ...["connector_address", "connector_unreachable", "connector_sign_in"],
  ]);
  const isCode = (step: ToolStep) => !step.via && step.tool === "run_code";
  const ongoing = (step: ToolStep) => step.status === "waiting" || step.status === "running";
  /** Something was masked in what left. */
  const hid = (step: ToolStep) => step.input !== step.input_anonymized;
  const input = (step: ToolStep) => paired(step.input_anonymized, step.input, none);
  const output = (step: ToolStep) => paired(step.output_anonymized, step.output, none);

  /** It stopped before anything left. */
  const kept = (step: ToolStep) => step.status === "failed" && KEPT.has(step.error ?? "");

  function failure(step: ToolStep): string {
    const words = step.via || !isCode(step) ? t.sending[step.error ?? ""] : undefined;
    return words ?? t.failures[step.error ?? ""] ?? explainCode(step.error) ?? t.failure;
  }

  function title(step: ToolStep): string {
    if (step.via) {
      const { name } = step.via;
      if (step.status === "waiting") return `${t.viaWaiting(name)} `;
      if (step.status === "running") return `${t.viaRunning(name)} `;
      return `${kept(step) ? t.viaWanted(name) : t.viaDone(name)} `;
    }
    if (isCode(step)) {
      if (step.status === "waiting") return t.codeWaiting;
      return step.status === "running" ? t.codeRunning : t.codeDone;
    }
    if (step.tool !== "search_web") return step.tool;
    // The words of the search follow.
    if (step.status === "waiting") return `${t.searchWaiting} `;
    if (kept(step)) return `${t.searchWanted} `;
    return `${step.by_provider ? t.searchedByProvider : step.status === "running" ? t.searching : t.searched} `;
  }
</script>

<ul class="steps" role="list" aria-label={t.steps}>
  {#each steps as step (step.id)}
    {@const program = programs.get(step.id)}
    <li>
      {#if program?.active && program instanceof Consent}
        <ConsentPanel consent={program} />
      {:else if program?.active && !(program instanceof Consent)}
        <ProgramPanel {program} />
      {:else}
        <details>
          <summary>
            <Icon of={step.via ? Plug : isCode(step) ? SquareTerminal : Globe} size={15} />
            <span class="said">
              {title(step)}{#if step.via}<span class="words">{step.via.title}</span>{:else if !isCode(step)}<span class="words" use:plain={input(step)}></span>{/if}
            </span>
            {#if ongoing(step)}<span class="spin"><Icon of={LoaderCircle} size={14} /></span>{/if}
          </summary>
          <div class="inside">
            {#if isCode(step)}
              <p>{t.codeLeft}</p>
              <pre use:plain={input(step)}></pre>
            {:else if step.via}
              <p>{kept(step) || step.status === "waiting" ? t.wouldLeave(step.via.host) : t.left(step.via.host)}</p>
              <!-- The exact text, with tokens or values as the service gets it. -->
              <pre>{step.leaves ?? step.input_anonymized}</pre>
            {/if}
            {#if step.output_anonymized}
              <p>{step.status === "failed" ? t.told : t.cameBack}</p>
              <pre use:plain={output(step)}></pre>
            {:else if step.by_provider}
              <p>{t.notReadHere}</p>
            {/if}
          </div>
        </details>
        {#if step.status === "failed"}
          <p class="note failed"><Icon of={TriangleAlert} size={14} />{failure(step)}</p>
        {:else if !step.via && !isCode(step) && hid(step)}
          <p class="note">{t.hiddenInSearch}</p>
        {/if}
      {/if}
      {#if step.files.length}<MadeFiles files={step.files} program={program instanceof Consent ? undefined : program} />{/if}
    </li>
  {/each}
</ul>

<style>
  .steps {
    display: grid;
    gap: 8px;
    margin-bottom: 10px;
    padding: 0;
    list-style: none;
  }
  li {
    min-width: 0;
  }
  details,
  .note {
    color: var(--ink-2);
    font-size: var(--text-s);
  }
  summary {
    display: flex;
    align-items: center;
    gap: 7px;
    width: fit-content;
    max-width: 100%;
    min-height: 28px;
    cursor: pointer;
  }
  .said {
    min-width: 0;
    overflow-wrap: anywhere;
    text-decoration: underline;
    text-decoration-color: var(--edge);
    text-underline-offset: 3px;
  }
  .words {
    color: var(--ink);
    font-weight: 580;
  }
  .inside {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 6px;
    margin: 4px 0 6px;
    padding: 10px 12px;
    border: 1px solid var(--line);
    border-radius: var(--r-field);
  }
  pre {
    max-height: 260px;
    margin: 0;
    padding: 8px 10px;
    overflow: auto;
    border-radius: var(--r-small);
    background: var(--sunk);
    color: var(--ink);
    font-family: var(--mono);
    font-size: var(--text-s);
    line-height: 1.6;
    overflow-wrap: anywhere;
    white-space: pre-wrap;
  }
  .note {
    display: flex;
    align-items: baseline;
    gap: 6px;
  }
  .note :global(svg) {
    flex: none;
    align-self: center;
  }
  .failed {
    color: var(--bare);
  }
  .spin {
    display: inline-grid;
    animation: spin 900ms linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(1turn);
    }
  }
</style>
