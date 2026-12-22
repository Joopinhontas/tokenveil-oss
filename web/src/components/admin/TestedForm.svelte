<script lang="ts">
  import type { Snippet } from "svelte";
  import type { TestResult } from "../../lib/api/types";
  import { describeError, describeTest } from "../../lib/i18n/errors";
  import { i18n } from "../../lib/i18n/index.svelte";
  import Notice from "../ui/Notice.svelte";

  /** A form whose settings can be tried on the real server before they are saved. */
  let {
    test,
    save,
    submitLabel,
    locked = false,
    children,
  }: {
    test: () => Promise<TestResult>;
    save: () => Promise<unknown>;
    submitLabel?: string | undefined;
    locked?: boolean;
    children: Snippet;
  } = $props();

  let busy = $state<"test" | "save" | null>(null);
  let outcome = $state.raw<{ ok: boolean; text: string; quote?: string } | null>(null);
  let form: HTMLFormElement;

  async function run(kind: "test" | "save") {
    if (!form.reportValidity()) return;
    busy = kind;
    outcome = null;
    try {
      if (kind === "test") {
        const result = await test();
        outcome = { ok: result.ok, ...describeTest(result) };
      } else {
        await save();
        outcome = { ok: true, text: i18n.t.common.saved };
      }
    } catch (error) {
      outcome = { ok: false, text: describeError(error) };
    } finally {
      busy = null;
    }
  }
</script>

<form
  bind:this={form}
  class="stack"
  onsubmit={(event) => {
    event.preventDefault();
    void run("save");
  }}
>
  {@render children()}
  {#if outcome}
    <Notice kind={outcome.ok ? "success" : "error"}>
      {outcome.text}
      {#if outcome.quote}<span class="quote">{i18n.t.errors.quoted} <q lang="en">{outcome.quote}</q></span>{/if}
    </Notice>
  {/if}
  <div class="row">
    {#if !locked}
      <button class="btn btn-main" type="submit" disabled={busy !== null}>{submitLabel ?? i18n.t.common.save}</button>
    {/if}
    <button class="btn" type="button" disabled={busy !== null} onclick={() => run("test")}>
      {busy === "test" ? i18n.t.common.testing : i18n.t.common.test}
    </button>
  </div>
</form>

<style>
  .quote {
    display: block;
    margin-top: 4px;
    font-size: var(--text-s);
    overflow-wrap: anywhere;
  }
</style>
