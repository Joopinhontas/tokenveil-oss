<script lang="ts">
  import Veiled from "../../components/chat/Veiled.svelte";
  import { plain } from "../../components/chat/plain";
  import CopyButton from "../../components/ui/CopyButton.svelte";
  import DropFiles from "../../components/ui/DropFiles.svelte";
  import Notice from "../../components/ui/Notice.svelte";
  import Working from "../../components/ui/Working.svelte";
  import { describeError } from "../../lib/i18n/errors";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { elsewhere as trip, type ShareOptions } from "../../lib/state/elsewhere.svelte";
  import { session } from "../../lib/state/session.svelte";
  import { countTokens } from "../../lib/tokens/parse";
  import FileButton from "./FileButton.svelte";
  import MaskedCopy from "./MaskedCopy.svelte";
  import RestoredCopy from "./RestoredCopy.svelte";
  import ShareSettings from "./ShareSettings.svelte";
  import Step from "./Step.svelte";

  /** What can come back changed. The others are read, and only their text leaves. */
  const WRITTEN = ".docx,.xlsx,.pptx,.txt,.md,.log,.csv,.tsv,.json";
  const READ = `${WRITTEN},.pdf,.png,.jpg,.jpeg`;

  const t = $derived(i18n.t.share);
  let options = $state<ShareOptions>({ title: "", expires: "24", exportable: false });
  let problem = $state.raw<{ back: boolean; text: string } | null>(null);
  let replyField = $state<HTMLTextAreaElement>();
  let over = $state(false);
  const sent = $derived(Boolean(trip.code));
  const giving = $derived(!sent || trip.adding);
  const paste = $derived.by(() => {
    if (!trip.masked && trip.file) return t.giveFile;
    if (trip.masked && trip.file?.file) return t.giveBoth;
    return sent && trip.copied ? t.copied : t.paste;
  });

  async function attempt(back: boolean, action: () => Promise<void>) {
    problem = null;
    try {
      await action();
    } catch (error) {
      problem = { back, text: describeError(error) };
    }
  }

  async function mask(event: SubmitEvent) {
    event.preventDefault();
    await attempt(false, () => trip.mask(options));
    if (!problem) replyField?.focus({ preventScroll: true });
  }

  const give = (file: File) => attempt(false, () => trip.maskFile(file, options));
  const bring = (file: File) => attempt(true, () => trip.restoreFile(file));

  function restart() {
    problem = null;
    options = { title: "", expires: "24", exportable: false };
    trip.reset();
  }
</script>

{#if session.copiesFiles}
  <DropFiles bind:over onfiles={([file]) => file && !trip.busy && void (giving ? give(file) : bring(file))} />
{/if}
{#if over}<p class="drop">{giving ? t.dropToMask : t.dropToRestore}</p>{/if}

<ol role="list">
  <Step number={1} title={session.copiesFiles ? t.start : t.write} status={giving ? "current" : "done"}>
    {#if giving}
      <form class="stack" onsubmit={mask}>
        {#if trip.adding}<p class="hint">{t.addHelp}</p>{/if}
        <!-- svelte-ignore a11y_autofocus -->
        <textarea
          class="input"
          rows="8"
          aria-label={t.write}
          placeholder={t.textPlaceholder}
          bind:value={trip.text}
          required
          autofocus
        ></textarea>
        {#if problem && !problem.back}<Notice kind="error">{problem.text}</Notice>{/if}
        <div class="row">
          <button class="btn btn-main" type="submit" disabled={trip.busy || !trip.text.trim()}>{t.submit}</button>
          {#if session.copiesFiles}<FileButton label={t.chooseFile} accept={READ} disabled={trip.busy} onfile={give} />{/if}
          {#if trip.adding}
            <button class="btn btn-quiet" type="button" onclick={() => (trip.adding = false)}>{i18n.t.common.cancel}</button>
          {/if}
        </div>
        {#if session.copiesFiles}<p class="hint">{t.fileHelp}</p>{/if}
        {#if trip.reading}<Working label={t.reading(trip.reading)} />{/if}
        {#if !trip.adding}<ShareSettings bind:options />{/if}
      </form>
    {:else}
      {#if trip.name}<p class="hint name">{trip.name}</p>{/if}
      <div class="row">
        {#if !trip.name}
          <button class="btn btn-small" type="button" disabled={trip.busy} onclick={() => (trip.adding = true)}>
            {session.copiesFiles ? t.add : t.addText}
          </button>
        {/if}
        <button class="btn btn-small" type="button" disabled={trip.busy} onclick={restart}>{t.again}</button>
      </div>
    {/if}
  </Step>

  <Step number={2} title={paste} status={sent ? (trip.restored || trip.returned || trip.name ? "done" : "current") : "next"}>
    {#if trip.file}<MaskedCopy file={trip.file} />{/if}
    {#if trip.masked}
      <div class="sheet veiled"><Veiled text={trip.masked} /></div>
      {#if !trip.file && countTokens(trip.masked) === 0}<Notice>{t.nothingMasked}</Notice>{/if}
      <CopyButton text={trip.masked} label={trip.copied ? t.copyAgain : undefined} kind={trip.copied ? "button" : "main"} />
    {/if}
  </Step>

  <Step number={3} title={t.bringBack} status={sent ? "current" : "next"}>
    {#if sent}
      <form class="stack" onsubmit={(event) => (event.preventDefault(), void attempt(true, () => trip.restore()))}>
        {#if trip.file?.file}<p class="hint">{t.keepTokens}</p>{/if}
        <textarea
          class="input"
          rows={trip.restored || trip.file?.file ? 3 : 6}
          aria-label={t.bringBack}
          placeholder={t.replyPlaceholder}
          bind:this={replyField}
          bind:value={trip.reply}
          onpaste={() => setTimeout(() => void attempt(true, () => trip.restore()))}
          required
        ></textarea>
        {#if problem?.back}<Notice kind="error">{problem.text}</Notice>{/if}
        <div class="row">
          <button class="btn" class:btn-main={!trip.restored && !trip.returned} type="submit" disabled={trip.busy || !trip.reply.trim()}>
            {t.restoreSubmit}
          </button>
          {#if session.copiesFiles}<FileButton label={t.bringFile} accept={WRITTEN} disabled={trip.busy} onfile={bring} />{/if}
        </div>
        {#if trip.reading && !giving}<Working label={t.reading(trip.reading)} />{/if}
      </form>
      <div class="answer" role="status">
        {#if trip.returned}
          <RestoredCopy file={trip.returned} />
        {:else if trip.restored}
          <h3>{t.restoreResult}</h3>
          {#if trip.withoutToken}
            <Notice>{t.noToken}</Notice>
          {:else if trip.unknown}
            <Notice kind="error">{t.unknownTokens(trip.unknown)}</Notice>
          {/if}
          <div class="sheet" data-view="real" use:plain={trip.segments}></div>
          <CopyButton text={trip.restored} kind="main" />
        {/if}
      </div>
    {/if}
  </Step>
</ol>

<style>
  form {
    width: 100%;
  }
  .drop {
    padding: 28px 16px;
    border: 2px dashed var(--edge);
    border-radius: var(--r-panel);
    background: var(--sunk);
    font-weight: 620;
    text-align: center;
  }
  .name {
    overflow-wrap: anywhere;
  }
  .sheet {
    width: 100%;
    max-height: 38vh;
    overflow: auto;
    padding: 14px 16px;
    border: 1px solid var(--edge);
    border-radius: var(--r-panel);
    background: var(--raised);
    line-height: 1.75;
    overflow-wrap: anywhere;
    white-space: pre-wrap;
  }
  .veiled {
    border-color: var(--veil-line);
    background: var(--veiled);
  }
  .answer {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 12px;
    justify-items: start;
    width: 100%;
  }
  .answer:empty {
    display: none;
  }
  h3 {
    font-weight: 620;
  }
</style>
