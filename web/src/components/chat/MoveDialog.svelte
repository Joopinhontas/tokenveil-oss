<script lang="ts">
  import { untrack } from "svelte";
  import { describeError } from "../../lib/i18n/errors";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { chats } from "../../lib/state/chats.svelte";
  import { projects } from "../../lib/state/projects.svelte";
  import Choices from "../ui/Choices.svelte";
  import Dialog from "../ui/Dialog.svelte";
  import Notice from "../ui/Notice.svelte";

  /** Puts a conversation in a project, or takes it out. */
  let { id, onclose }: { id: number; onclose: () => void } = $props();

  const t = $derived(i18n.t.projects);
  const NONE = "none";
  const current = untrack(() => String(projects.find(chats.find(id)?.project_id)?.id ?? NONE));
  let wanted = $state(current);
  let problem = $state("");
  let busy = $state(false);
  const options = $derived([
    { value: NONE, label: t.noProject },
    ...(projects.list ?? [])
      .filter((project) => !project.archived || String(project.id) === current)
      .map((project) => ({ value: String(project.id), label: project.name })),
  ]);

  async function move(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    try {
      await chats.move(id, wanted === NONE ? null : Number(wanted));
      onclose();
    } catch (error) {
      problem = describeError(error);
      void projects.load();
    } finally {
      busy = false;
    }
  }
</script>

<Dialog title={t.move} {onclose}>
  <form class="stack" onsubmit={move}>
    <p class="hint">{t.moveHelp}</p>
    <Choices label={t.move} {options} value={wanted} onchange={(value) => (wanted = value)} />
    {#if problem}<Notice kind="error">{problem}</Notice>{/if}
    <!-- Within reach however many projects there are. -->
    <div class="end">
      <button class="btn btn-main" type="submit" disabled={busy || wanted === current}>{t.moveAction}</button>
    </div>
  </form>
</Dialog>

<style>
  .end {
    position: sticky;
    bottom: 0;
    display: grid;
    margin: -8px 0 -20px;
    padding: 8px 0 20px;
    background: var(--sheet);
  }
</style>
