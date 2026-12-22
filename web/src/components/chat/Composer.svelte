<script lang="ts">
  import { ArrowUp, Check, Info, LoaderCircle, Paperclip, TriangleAlert } from "lucide";
  import { describeError } from "../../lib/i18n/errors";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { CHAT_FORMATS, type ComposerState } from "../../lib/state/composer.svelte";
  import { memory } from "../../lib/state/memory.svelte";
  import { session } from "../../lib/state/session.svelte";
  import { tools } from "../../lib/state/tools.svelte";
  import { toasts } from "../../lib/state/toasts.svelte";
  import DropFiles from "../ui/DropFiles.svelte";
  import Icon from "../ui/Icon.svelte";
  import Notice from "../ui/Notice.svelte";
  import Seal from "../ui/Seal.svelte";
  import AttachmentChip from "./AttachmentChip.svelte";
  import ComposerField from "./ComposerField.svelte";
  import ModelPicker from "./ModelPicker.svelte";
  import Outgoing from "./Outgoing.svelte";
  import ToolsMenu from "./ToolsMenu.svelte";

  let { state: draft, reply }: { state: ComposerState; reply: boolean } = $props();

  const t = $derived(i18n.t.composer);
  const preview = $derived(draft.preview);
  const count = $derived(preview.count);
  const id = $props.id();
  /** What the server could not read in the files: it does not leave either, and the person must know before sending. */
  const notRead = $derived(
    draft.attachments
      .filter((file) => file.state === "ready")
      .flatMap((file) =>
        file.notes.flatMap(({ note, pages }) => {
          const said = i18n.t.projects.notes[note]?.(pages ?? []);
          return said ? [t.notRead(file.file.name, said)] : [];
        }),
      ),
  );

  /** Why a tool that is on will not serve this message. */
  const toolless = $derived.by(() => {
    const wanted = tools.of(draft.conversation);
    if (!wanted.web && !wanted.code && !wanted.connectors.length) return "";
    if (draft.bare) return i18n.t.tools.notInClear;
    const model = session.modelOf(draft.choice);
    if (model?.tools === false) return i18n.t.tools.modelWithout(model.label);
    return wanted.web && model?.web === false ? i18n.t.tools.modelWithoutWeb(model.label) : "";
  });
  $effect(() => void tools.load(draft.conversation));
  $effect(() => {
    if (preview.state === "failed") void draft.explain(preview.error);
  });

  let picker = $state<HTMLInputElement>();
  let field = $state<HTMLTextAreaElement>();
  let selected = $state("");
  let dragging = $state(false);

  const status = $derived.by(() => {
    if (draft.empty) return "";
    if (preview.state === "checking") return t.checking;
    // In clear, the warning above already says how many values leave.
    if (preview.state === "ready" && !draft.bare) return count ? t.found(count) : t.nothing;
    return "";
  });

  async function protect() {
    const term = selected;
    selected = "";
    try {
      await draft.protect(term);
      toasts.show(t.protectDone(term));
    } catch (error) {
      toasts.fail(error);
    }
  }

  function attach(files: File[]) {
    if (!files.length) return;
    if (session.chatFiles) void draft.attach(files);
    else toasts.show(i18n.t.errors.codes.files_unavailable!, "error");
    field?.focus();
  }

  $effect(() => {
    void draft;
    if (matchMedia("(pointer: fine)").matches) field?.focus();
  });
</script>

<DropFiles bind:over={dragging} onfiles={attach} />

<form
  class="composer"
  class:bare={draft.bare}
  onsubmit={(event) => {
    event.preventDefault();
    void draft.send();
  }}
>
  {#if draft.blocked}
    <div class="above">
      <Notice kind="error" title={t.failedTitle}>
        {draft.cause ? describeError(draft.cause) : t.failed}
        {draft.culprit}
        {#snippet action()}
          <button class="btn btn-small" type="button" onclick={() => void draft.send()}>{i18n.t.common.retry}</button>
        {/snippet}
      </Notice>
    </div>
  {:else if draft.joint && !draft.choice && session.catalogLoaded}
    <div class="above"><Notice>{i18n.t.errors.codes.personal_in_shared}</Notice></div>
  {:else if preview.state === "limited"}
    <div class="above"><Notice>{t.limited}</Notice></div>
  {:else if toolless}
    <div class="above"><Notice>{toolless}</Notice></div>
  {/if}

  <div class="box">
    {#if dragging}<div class="drop">{t.drop}</div>{/if}

    {#if draft.attachments.length}
      <div class="files">
        {#each draft.attachments as file (file)}
          <AttachmentChip {file} onremove={() => draft.detach(file)} />
        {/each}
      </div>
      {#if notRead.length}
        <div class="unread" role="group" aria-labelledby="{id}-unread">
          <p id="{id}-unread"><Icon of={Info} size={15} />{t.notReadTitle}</p>
          <ul>
            {#each notRead as note (note)}<li>{note}</li>{/each}
          </ul>
        </div>
      {/if}
    {/if}

    <ComposerField
      bind:text={() => draft.text, (text) => {
        draft.text = text;
        draft.changed();
      }}
      bind:field
      checked={preview.source}
      segments={preview.segments}
      label={t.label}
      placeholder={reply ? t.placeholderReply : t.placeholder}
      describedby="{id}-hint"
      onsend={() => void draft.send()}
      onfiles={attach}
      onselect={(text) => (selected = text)}
      onpasted={(text) => draft.came(text)}
    />

    {#if draft.bare}
      <div class="warning">
        <Icon of={TriangleAlert} size={16} />
        <span>{t.bareWarning(preview.state === "ready" ? count : 0)}</span>
        <button type="button" onclick={() => (draft.bare = false)}>{t.bareAction}</button>
      </div>
    {:else if !draft.empty && count && preview.state !== "failed"}
      <Outgoing masked={preview.masked} segments={preview.segments} />
    {/if}

    <div class="bar" class:selecting={selected}>
      {#if session.chatFiles}
        <button class="icon-btn" type="button" aria-label={t.attach} title={t.attach} onclick={() => picker?.click()}>
          <Icon of={Paperclip} />
        </button>
        <input
          bind:this={picker}
          type="file"
          multiple
          hidden
          accept={CHAT_FORMATS.join(",")}
          onchange={(event) => {
            attach([...(event.currentTarget.files ?? [])]);
            event.currentTarget.value = "";
          }}
        />
      {/if}
      <button
        class="protect"
        type="button"
        role="switch"
        aria-checked={!draft.bare}
        aria-label={t.protectedHelp}
        title={t.protectedHelp}
        onclick={() => {
          draft.bare = !draft.bare;
          draft.changed();
        }}
      >
        <Seal state={draft.bare ? "bare" : "masked"} count="" size={25} />
        <span>{draft.bare ? t.bare : t.protected}</span>
      </button>
      {#if tools.any || (memory.on && !draft.joint)}
        <ToolsMenu conversation={draft.conversation} project={draft.place} joint={draft.joint} onmemory={() => draft.recheck()} />
      {/if}
      <ModelPicker company={draft.joint} />

      <div class="end">
        {#if selected}
          <button class="btn btn-small" type="button" onpointerdown={(event) => event.preventDefault()} onclick={protect}>
            {t.protectSelection}
          </button>
        {:else}
          <span class="status" class:quiet={preview.state === "checking"} aria-live="polite">
            {#if preview.state === "ready" && status}<Icon of={Check} size={14} />{/if}{status}
          </span>
        {/if}
        <button
          class="send"
          type="submit"
          aria-label={draft.sending ? t.sending : draft.bare ? t.sendBare : t.sendVeiled}
          title={draft.bare ? t.sendBare : t.sendVeiled}
          disabled={!draft.canSend}
        >
          {#if draft.sending}<span class="spin"><Icon of={LoaderCircle} size={19} /></span>{:else}<Icon of={ArrowUp} size={19} />{/if}
        </button>
      </div>
    </div>
  </div>
  <p class="keys" id="{id}-hint">{t.hint}</p>
</form>

<style>
  .composer {
    width: 100%;
  }
  .above {
    margin-bottom: 8px;
  }
  .box {
    position: relative;
    border: 1px solid var(--edge);
    border-radius: var(--r-sheet);
    background: var(--raised);
    box-shadow: 0 6px 20px -12px rgb(0 0 0 / 28%);
  }
  .box:focus-within {
    border-color: var(--ink);
  }
  .bare .box {
    border-color: var(--bare);
  }
  .drop {
    position: absolute;
    z-index: 2;
    inset: 0;
    display: grid;
    place-items: center;
    border: 2px dashed var(--veil);
    border-radius: inherit;
    background: var(--veiled);
    color: var(--veil);
    font-weight: 620;
    pointer-events: none;
  }
  .files {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    padding: 10px 10px 0;
  }
  .unread {
    margin: 8px 10px 0;
    padding: 8px 12px;
    border-radius: var(--r-field);
    background: var(--sunk);
    color: var(--ink-2);
    font-size: var(--text-s);
  }
  .unread p {
    display: flex;
    align-items: center;
    gap: 6px;
    color: var(--ink);
    font-weight: 580;
  }
  .unread ul {
    margin: 4px 0 0;
    padding-left: 21px;
  }
  .warning {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    margin: 4px 8px 0;
    padding: 8px 12px;
    border-radius: var(--r-field);
    background: var(--bare-soft);
    color: var(--bare);
    font-weight: 580;
  }
  .warning button {
    margin-left: auto;
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 2px;
    padding: 6px 8px 8px;
    container-type: inline-size;
  }
  .protect {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    min-height: var(--control);
    padding: 0 10px 0 8px;
    border-radius: var(--r-field);
    color: var(--ink-2);
    font-weight: 560;
    white-space: nowrap;
  }
  .protect:hover {
    background: var(--hover);
    color: var(--ink);
  }
  .bare .protect {
    color: var(--bare);
  }
  .end {
    display: flex;
    flex: 1 0 auto;
    align-items: center;
    justify-content: flex-end;
    gap: 10px;
    margin-left: 4px;
  }
  .status {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    color: var(--ink-2);
    font-size: var(--text-s);
    white-space: nowrap;
  }
  .quiet {
    color: var(--ink-3);
  }
  .send {
    display: grid;
    flex: none;
    place-items: center;
    width: calc(var(--control) + 10px);
    height: var(--control);
    background: var(--veil-solid);
    clip-path: polygon(9px 0, calc(100% - 9px) 0, 100% 50%, calc(100% - 9px) 100%, 9px 100%, 0 50%);
    color: #fff;
    transition: filter var(--fast);
  }
  .send:hover:not(:disabled) {
    filter: brightness(1.14);
  }
  .send:focus-visible {
    background: var(--ink);
    color: var(--sheet);
  }
  .bare .send {
    background: var(--bare);
    color: var(--sheet);
  }
  .send:disabled {
    background: var(--press);
    color: var(--ink-3);
  }
  .spin {
    animation: spin 900ms linear infinite;
  }
  .keys {
    padding: 7px 0 0;
    color: var(--ink-3);
    font-size: var(--text-xs);
    text-align: center;
  }
  @keyframes spin {
    to {
      transform: rotate(1turn);
    }
  }
  @media (pointer: coarse) {
    .keys {
      display: none;
    }
  }
  @media (max-width: 560px) {
    .status {
      display: none;
    }
    .end {
      gap: 4px;
    }
  }
  /* What is selected is the matter of the moment: on a phone, its button takes the place of the choices. */
  @container (max-width: 480px) {
    .bar.selecting > :global(:not(.protect, .end)) {
      display: none;
    }
  }
</style>
