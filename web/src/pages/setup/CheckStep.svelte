<script lang="ts">
  import { Check, CircleAlert, TriangleAlert } from "lucide";
  import { onMount } from "svelte";
  import Veiled from "../../components/chat/Veiled.svelte";
  import Async from "../../components/ui/Async.svelte";
  import CopyButton from "../../components/ui/CopyButton.svelte";
  import Icon from "../../components/ui/Icon.svelte";
  import Notice from "../../components/ui/Notice.svelte";
  import { admin, setup } from "../../lib/api/endpoints";
  import type { HealthCheck } from "../../lib/api/types";
  import { describeError, explainCode } from "../../lib/i18n/errors";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { Preview } from "../../lib/state/preview.svelte";
  import { Resource } from "../../lib/state/resource.svelte";
  import { toasts } from "../../lib/state/toasts.svelte";

  let { ondone }: { ondone: () => void } = $props();

  const t = $derived(i18n.t.setup);
  const BACKUP = "docker exec tokenveil tokenveil backup";
  const icons = { ok: Check, warning: CircleAlert, error: TriangleAlert };
  const preview = new Preview();
  const none = new Map<string, string>();
  /** This page is the end of the installation: it does not report it as unfinished. */
  const health = new Resource(async () => ((await admin.health()) ?? []).filter((check) => check.id !== "setup"));
  const said = ({ code = "", about = [], state }: HealthCheck) =>
    state === "ok" ? null : (t.healthDetails[code]?.(about) ?? explainCode(code));
  let text = $state(i18n.t.setup.checkSample);

  onMount(() => {
    void preview.run(0, text, none);
    return () => preview.reset();
  });

  async function finish() {
    try {
      await setup.complete();
      ondone();
    } catch (error) {
      toasts.fail(error);
    }
  }
</script>

<p class="intro">{t.checkIntro}</p>
<div class="proof">
  <label>
    <span>{t.checkBefore}</span>
    <textarea
      class="input"
      rows="5"
      bind:value={() => text, (value) => ((text = value), preview.schedule(0, value, none))}
      spellcheck="false"
    ></textarea>
  </label>
  <div class="after">
    <span id="after">{t.checkAfter}</span>
    <p aria-labelledby="after" aria-live="polite" class:stale={preview.state === "checking"}>
      {#if preview.state === "failed"}
        <Notice kind="error">{describeError(preview.error)}</Notice>
      {:else}
        <Veiled text={preview.masked} />
      {/if}
    </p>
  </div>
</div>

<div>
  <h2>{t.health}</h2>
  <Async of={health}>
    {#snippet children(checks)}
      <ul class="lines" role="list">
        {#each checks as check (check.id)}
          <li>
            <div class="grow">
              <p class="name">{t.healthNames[check.id] ?? check.id}</p>
              {#if said(check)}<p class="hint">{said(check)}</p>{/if}
            </div>
            <span class="state" class:error={check.state === "error"}>
              <Icon of={icons[check.state]} size={15} />{t.healthStates[check.state]}
            </span>
          </li>
        {/each}
      </ul>
    {/snippet}
  </Async>
</div>
<div class="backup">
  <p>{t.backup}</p>
  <div class="row"><code>{BACKUP}</code><CopyButton text={BACKUP} kind="icon" /></div>
</div>
<button class="btn btn-main" type="button" onclick={finish}>{t.finish}</button>

<style>
  .intro {
    margin-top: -10px;
    color: var(--ink-2);
  }
  .proof {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    gap: 14px;
  }
  label,
  .after {
    display: grid;
    grid-template-rows: auto minmax(0, 1fr);
    gap: 6px;
  }
  label > span,
  .after > span {
    font-weight: 580;
  }
  .after > span {
    color: var(--veil);
  }
  textarea {
    line-height: 1.8;
    resize: none;
  }
  .after p {
    max-height: 320px;
    padding: 8px 12px;
    overflow: auto;
    border: 1px solid var(--veil-line);
    border-radius: var(--r-field);
    background: var(--veiled);
    line-height: 1.8;
    overflow-wrap: anywhere;
    transition: opacity var(--fast);
    white-space: pre-wrap;
  }
  .after .stale {
    opacity: 0.6;
  }
  h2 {
    margin-bottom: 8px;
    font-weight: 620;
  }
  .lines > li {
    min-height: 44px;
    padding: 7px 0;
  }
  .name {
    font-weight: 560;
  }
  .state {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-weight: 560;
  }
  .error {
    color: var(--bare);
  }
  .backup {
    display: grid;
    gap: 4px;
  }
  code {
    padding: 6px 10px;
    border-radius: var(--r-field);
    background: var(--sunk);
    font-size: var(--text-s);
    overflow-wrap: anywhere;
  }
  @media (max-width: 640px) {
    .proof {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
