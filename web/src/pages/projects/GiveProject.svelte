<script lang="ts">
  import Dialog from "../../components/ui/Dialog.svelte";
  import Field from "../../components/ui/Field.svelte";
  import Notice from "../../components/ui/Notice.svelte";
  import { projects } from "../../lib/api/endpoints";
  import { describeError } from "../../lib/i18n/errors";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { toasts } from "../../lib/state/toasts.svelte";

  let {
    id,
    owner,
    onclose,
    ongiven,
  }: {
    id: number;
    /** Whose project an administrator gives. Absent when it is one's own. */
    owner?: string | undefined;
    onclose: () => void;
    ongiven: () => void;
  } = $props();

  const t = $derived(i18n.t.projects);
  let person = $state("");
  let problem = $state("");
  let busy = $state(false);
  /** Stays open when terms stopped protecting the project: nobody reads a passing message. */
  let lost = $state(0);

  async function give(event: SubmitEvent) {
    event.preventDefault();
    const name = person.trim();
    busy = true;
    problem = "";
    try {
      lost = (await (owner === undefined ? projects.give : projects.reassign)(id, name)).lost_terms;
      toasts.show(t.given(name));
      ongiven();
      if (!lost) onclose();
    } catch (error) {
      problem = describeError(error);
    } finally {
      busy = false;
    }
  }
</script>

<Dialog title={owner === undefined ? t.give : t.giveNumber(id)} {onclose}>
  {#if lost}
    <Notice>{owner === undefined ? t.lostTerms(lost) : t.lostTermsOf(lost, owner)}</Notice>
    <button class="btn btn-main" type="button" onclick={onclose}>{t.understood}</button>
  {:else}
    <form class="stack" onsubmit={give}>
      {#if owner !== undefined}
        <ul>
          {#each t.giveChanges(owner) as change (change)}<li>{change}</li>{/each}
        </ul>
      {/if}
      <Field label={t.person} help={owner === undefined ? t.giveHelp : undefined}>
        {#snippet children(field)}
          <input class="input" {...field} bind:value={person} autocapitalize="none" spellcheck="false" required />
        {/snippet}
      </Field>
      {#if problem}<Notice kind="error">{problem}</Notice>{/if}
      <button class="btn btn-main" type="submit" disabled={busy || !person.trim()}>{t.giveAction}</button>
    </form>
  {/if}
</Dialog>

<style>
  ul {
    display: grid;
    gap: 6px;
    padding-left: 20px;
    list-style: disc;
  }
</style>
