<script lang="ts">
  import type { Segment } from "../../lib/tokens/align";
  import { markKnown, pairsOf } from "../../lib/tokens/align";

  /**
   * A textarea over a copy of its text. The copy draws the hatching under the
   * values that will be masked, and gives the field its height.
   */
  let {
    text = $bindable(),
    checked,
    segments,
    label,
    placeholder,
    describedby,
    onsend,
    onfiles,
    onselect,
    onpasted,
    field = $bindable(),
  }: {
    text: string;
    /** The text that `segments` describes. Ahead of it, known values stay marked. */
    checked: string;
    segments: readonly Segment[];
    label: string;
    placeholder: string;
    describedby: string;
    onsend: () => void;
    onfiles: (files: File[]) => void;
    onselect: (selection: string) => void;
    /** A text came in whole: it may be of somebody else. */
    onpasted: (text: string) => void;
    field?: HTMLTextAreaElement | undefined;
  } = $props();

  const marks = $derived(
    text && checked.startsWith(text) ? cut(segments, text.length) : markKnown(text, pairsOf(segments)),
  );

  /** Attached files follow the typed text in what was checked: keep the typed part. */
  function cut(all: readonly Segment[], length: number): Segment[] {
    const kept: Segment[] = [];
    let left = length;
    for (const segment of all) {
      if (left <= 0) break;
      const content = segment.kind === "text" ? segment.text : (segment.value ?? segment.token);
      if (segment.kind === "text") kept.push({ kind: "text", text: content.slice(0, left) });
      else kept.push({ ...segment, value: content.slice(0, left) });
      left -= content.length;
    }
    return kept;
  }

  function onkeydown(event: KeyboardEvent) {
    const touch = matchMedia("(pointer: coarse)").matches;
    if (event.key !== "Enter" || event.shiftKey || event.isComposing || (touch && !event.ctrlKey && !event.metaKey)) return;
    event.preventDefault();
    onsend();
  }

  function came(data: DataTransfer | null) {
    const text = data?.getData("text/plain") ?? "";
    if (text) onpasted(text);
  }

  function selection() {
    const value = field ? field.value.slice(field.selectionStart, field.selectionEnd).trim() : "";
    onselect(value.length >= 2 && value.length <= 80 && !value.includes("\n") ? value : "");
  }
</script>

<div class="field">
  <div class="copy" aria-hidden="true">
    {#each marks as part, index (index)}{#if part.kind === "text"}{part.text}{:else}<mark>{part.value}</mark>{/if}{/each}&#8203;
  </div>
  <textarea
    bind:this={field}
    bind:value={text}
    rows="1"
    aria-label={label}
    aria-describedby={describedby}
    {placeholder}
    enterkeyhint="enter"
    {onkeydown}
    onselect={selection}
    onblur={() => setTimeout(() => onselect(""), 200)}
    oninput={() => onselect("")}
    onpaste={(event) => {
      const pasted = [...(event.clipboardData?.files ?? [])];
      if (!pasted.length) return came(event.clipboardData);
      event.preventDefault();
      onfiles(pasted);
    }}
    ondrop={(event) => came(event.dataTransfer)}
  ></textarea>
</div>

<style>
  .field {
    display: grid;
    max-height: min(40vh, 340px);
    overflow-y: auto;
  }
  .copy,
  textarea {
    grid-area: 1 / 1;
    width: 100%;
    min-width: 0;
    min-height: 3.2em;
    margin: 0;
    padding: 14px 16px 6px;
    border: 0;
    background: none;
    font-size: var(--text-body);
    font-family: inherit;
    letter-spacing: 0;
    line-height: 1.6;
    overflow-wrap: anywhere;
    white-space: pre-wrap;
    word-break: normal;
  }
  .copy {
    color: transparent;
    pointer-events: none;
    user-select: none;
  }
  textarea {
    overflow: hidden;
    outline: none;
    resize: none;
  }
  mark {
    background: repeating-linear-gradient(-45deg, var(--veil-mark) 0 1.5px, transparent 1.5px 4.5px);
    box-shadow: inset 0 -2px 0 var(--veil);
    color: transparent;
    -webkit-box-decoration-break: clone;
    box-decoration-break: clone;
  }
  @media (pointer: coarse) {
    .copy,
    textarea {
      font-size: 1rem;
    }
  }
</style>
