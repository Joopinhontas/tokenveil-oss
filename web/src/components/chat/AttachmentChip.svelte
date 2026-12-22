<script lang="ts">
  import { FileText, LoaderCircle, TriangleAlert, X } from "lucide";
  import { describeError } from "../../lib/i18n/errors";
  import { i18n } from "../../lib/i18n/index.svelte";
  import type { Attachment } from "../../lib/state/composer.svelte";
  import Icon from "../ui/Icon.svelte";

  /** A file joined to the message. What leaves of it shows, masked, with the rest of the message. */
  let { file, onremove }: { file: Attachment; onremove: () => void } = $props();

  const t = $derived(i18n.t.composer);
  const words = $derived(file.text.split(/\s+/).filter(Boolean).length);
</script>

<div class="chip" class:failed={file.state === "failed"}>
  <span class="icon" class:spin={file.state === "reading"}>
    <Icon of={file.state === "reading" ? LoaderCircle : file.state === "failed" ? TriangleAlert : FileText} size={17} />
  </span>
  <span class="name">
    <span class="truncate">{file.file.name}</span>
    <small>
      {file.state === "reading" ? t.reading : file.state === "failed" ? describeError(file.error) : t.words(words)}
    </small>
  </span>
  <button class="icon-btn" type="button" aria-label={t.remove(file.file.name)} onclick={onremove}>
    <Icon of={X} size={16} />
  </button>
</div>

<style>
  .chip {
    display: flex;
    align-items: center;
    gap: 9px;
    max-width: 100%;
    padding: 4px 4px 4px 11px;
    border: 1px solid var(--line);
    border-radius: var(--r-field);
    background: var(--sunk);
  }
  .failed {
    border-color: var(--bare-line);
    background: var(--bare-soft);
  }
  .failed .icon {
    color: var(--bare);
  }
  .name {
    display: grid;
    min-width: 0;
    line-height: 1.3;
  }
  small {
    color: var(--ink-2);
    font-size: var(--text-xs);
  }
  .icon-btn {
    width: 32px;
    height: 32px;
  }
  .spin {
    animation: spin 900ms linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(1turn);
    }
  }
</style>
