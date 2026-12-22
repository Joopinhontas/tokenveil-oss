<script lang="ts">
  import { Check, Copy, FileText } from "lucide";
  import { describeError } from "../../lib/i18n/errors";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { markdown } from "../../lib/markdown/action";
  import type { Consent, Program } from "../../lib/state/programs.svelte";
  import type { Message } from "../../lib/state/thread.svelte";
  import { view } from "../../lib/state/view.svelte";
  import { splitAttachments } from "../../lib/tokens/attachments";
  import { copyText } from "../../lib/util/browser";
  import { formatDateTime } from "../../lib/util/time";
  import Icon from "../ui/Icon.svelte";
  import Notice from "../ui/Notice.svelte";
  import Seal, { type SealState } from "../ui/Seal.svelte";
  import Sources from "./Sources.svelte";
  import Steps from "./Steps.svelte";
  import Veiled from "./Veiled.svelte";
  import WebSources from "./WebSources.svelte";
  import { plain } from "./plain";

  let {
    message,
    question,
    modelName,
    author,
    programs,
    selected,
    oninspect,
    onresend,
  }: {
    message: Message;
    /** The message this one answers, to say how it left. */
    question?: Message | undefined;
    modelName: string;
    /** Shown where several people write. */
    author?: string | undefined;
    /** Those of this page, by step. */
    programs: ReadonlyMap<number, Program | Consent>;
    selected: boolean;
    oninspect: () => void;
    onresend?: (() => void) | undefined;
  } = $props();

  const t = $derived(i18n.t);
  const isUser = $derived(message.role === "user");
  const parts = $derived(isUser ? splitAttachments(message.segments) : []);
  const isLong = $derived(isUser && (message.masked.length > 2600 || message.masked.split("\n").length > 30));
  let expanded = $state(false);
  let copied = $state(false);

  const seal = $derived.by((): SealState => {
    if (message.status === "pending" && !message.masked) return "pending";
    if (message.status === "no-reply") return "failed";
    if (message.inClear) return "bare";
    return message.count ? "masked" : "nothing";
  });
  const sealLabel = $derived(
    seal === "masked"
      ? (isUser ? t.seal.masked : t.seal.maskedReply)(message.count)
      : seal === "bare"
        ? t.seal.bare
        : seal === "failed"
          ? t.seal.failed
          : t.seal.nothing,
  );

  async function copy() {
    if (!(await copyText(view.veiled ? message.masked : message.real))) return;
    copied = true;
    setTimeout(() => (copied = false), 1600);
  }
</script>

<article class:user={isUser} class:selected aria-label={isUser ? (author ?? t.common.you) : t.thread.assistant}>
  <div class="margin">
    {#if seal === "pending" || (seal === "failed" && !message.masked)}
      <span class="seal"><Seal state={seal} /></span>
    {:else}
      <button class="seal" type="button" aria-label={sealLabel} title={sealLabel} aria-pressed={selected} onclick={oninspect}>
        <Seal state={seal} count={message.count} />
      </button>
    {/if}
    {#if seal === "bare"}<span class="word">{t.seal.bareWord}</span>{/if}
  </div>

  <div class="body">
    {#if isUser}
      {#if author}
        <p class="author truncate">
          {#if view.veiled && message.authorMasked}<Veiled text={message.authorMasked} />{:else}{author}{/if}
        </p>
      {/if}
      <div class="panel" class:clamped={isLong && !expanded}>
        {#each parts as part, index (index)}
          {#if part.file}
            <details>
              <summary><Icon of={FileText} size={16} />{t.thread.attached(part.file)}</summary>
              <div class="text" use:plain={part.segments}></div>
            </details>
          {:else}
            <div class="text" use:plain={part.segments}></div>
          {/if}
        {/each}
      </div>
      {#if isLong}
        <button class="btn btn-quiet btn-small" type="button" onclick={() => (expanded = !expanded)}>
          {expanded ? t.composer.collapse : t.composer.expand}
        </button>
      {/if}
    {:else}
      {#if message.steps.length}<Steps steps={message.steps} {programs} />{/if}
      {#if message.segments.length}
        <div class="md" use:markdown={{ segments: message.segments, finished: message.status !== "pending" }}></div>
      {:else if message.status === "pending" && !message.steps.length}
        <p class="waiting">{message.provider ? t.thread.waiting(modelName) : t.thread.writing}</p>
      {/if}
      {#if message.status === "no-reply"}
        <Notice
          kind="error"
          title={question?.inClear ? t.thread.noReplyBare(modelName) : t.thread.noReply(modelName)}
        >
          {describeError(message.error)}
          {#snippet action()}
            {#if onresend}
              <button class="btn btn-small" type="button" onclick={onresend}>{t.thread.resend}</button>
            {/if}
          {/snippet}
        </Notice>
      {/if}
    {/if}

    {#if isUser && message.steps.length}
      <!-- No reply came: what was asked of the tools stays with the question. -->
      <div class="orphans"><Steps steps={message.steps} {programs} /></div>
    {/if}
    {#if !view.veiled}<WebSources steps={message.steps} />{/if}
    {#if message.withoutTools}<p class="hint">{i18n.t.tools.answeredWithout(modelName)}</p>{/if}
    {#if message.withoutConnectors}<p class="hint">{i18n.t.tools.answeredUnplugged(modelName)}</p>{/if}
    {#if message.knowledge && !view.veiled}<Sources used={message.knowledge} />{/if}
    {#if message.status === "done" && message.segments.length}
      <footer>
        <button
          class="icon-btn"
          type="button"
          aria-label={view.veiled ? t.thread.copyVeiled : t.thread.copyReal}
          title={view.veiled ? t.thread.copyVeiled : t.thread.copyReal}
          onclick={copy}
        >
          <Icon of={copied ? Check : Copy} size={15} />
        </button>
        {#if !isUser}<span>{modelName}</span>{/if}
        {#if message.memory}
          <a href="#/settings/memory" title={t.memory.usedHelp} aria-label="{t.memory.used(message.memory)}. {t.memory.usedHelp}">{t.memory.used(message.memory)}</a>
        {/if}
        {#if message.truncated}<span>{t.together.cut}</span>{/if}
        <time datetime={new Date(message.createdAt * 1000).toISOString()}>{formatDateTime(message.createdAt)}</time>
      </footer>
    {/if}
  </div>
</article>

<style>
  article {
    display: grid;
    grid-template-columns: 64px minmax(0, 1fr);
    font-size: var(--text-body);
    line-height: 1.6;
  }
  .margin {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 3px;
  }
  .user .margin {
    padding-top: 9px;
  }
  button.seal {
    position: relative;
    transition: transform var(--fast) var(--ease);
  }
  button.seal::after {
    content: "";
    position: absolute;
    inset: -9px -5px;
  }
  button.seal:hover {
    transform: scale(1.08);
  }
  .selected button.seal {
    outline: 2px solid var(--veil);
    outline-offset: 3px;
    border-radius: 4px;
  }
  .word {
    color: var(--bare);
    font-size: var(--text-xs);
    font-weight: 620;
    white-space: nowrap;
  }
  .body {
    min-width: 0;
  }
  .author {
    margin-bottom: 4px;
    font-size: var(--text-ui);
    font-weight: 620;
  }
  .panel {
    display: grid;
    gap: 10px;
    padding: 11px 16px 12px;
    border: 1px solid var(--line);
    border-radius: var(--r-panel);
    background: var(--raised);
  }
  .clamped {
    max-height: 340px;
    overflow: hidden;
    -webkit-mask: linear-gradient(#000 78%, transparent);
    mask: linear-gradient(#000 78%, transparent);
  }
  .text {
    overflow-wrap: anywhere;
    white-space: pre-wrap;
  }
  details {
    border: 1px solid var(--line);
    border-radius: var(--r-field);
  }
  summary {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: var(--control);
    padding: 4px 12px;
    font-size: var(--text-ui);
    font-weight: 560;
    cursor: pointer;
  }
  details .text {
    max-height: 340px;
    overflow: auto;
    padding: 10px 12px;
    border-top: 1px solid var(--line);
    font-size: var(--text-s);
  }
  .orphans {
    margin-top: 10px;
  }
  .waiting {
    padding-top: 1px;
    color: var(--ink-2);
    animation: breathe 1.6s ease-in-out infinite;
  }
  .md + :global(.notice) {
    margin-top: 12px;
  }
  footer {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 32px;
    margin-left: -9px;
    color: var(--ink-3);
    font-size: var(--text-s);
    line-height: 1.4;
  }
  footer .icon-btn {
    position: relative;
    width: 32px;
    height: 32px;
    color: var(--ink-3);
  }
  footer .icon-btn::after {
    content: "";
    position: absolute;
    inset: -6px;
  }
  footer a {
    color: inherit;
  }
  time {
    opacity: 0;
    transition: opacity var(--fast);
  }
  article:hover time,
  article:focus-within time {
    opacity: 1;
  }
  @keyframes breathe {
    50% {
      opacity: 0.5;
    }
  }
  @media (max-width: 760px) {
    article {
      grid-template-columns: minmax(0, 1fr);
      gap: 6px;
    }
    .margin,
    .user .margin {
      flex-direction: row;
      align-items: center;
      gap: 8px;
      padding-top: 0;
    }
    time {
      opacity: 1;
    }
  }
</style>
