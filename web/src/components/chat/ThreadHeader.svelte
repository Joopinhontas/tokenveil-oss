<script lang="ts">
  import { FolderInput, Pencil, Star, StarOff, Trash2 } from "lucide";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { chats } from "../../lib/state/chats.svelte";
  import { memory } from "../../lib/state/memory.svelte";
  import { projects } from "../../lib/state/projects.svelte";
  import { router } from "../../lib/state/router.svelte";
  import { toasts } from "../../lib/state/toasts.svelte";
  import { view } from "../../lib/state/view.svelte";
  import Confirm from "../ui/Confirm.svelte";
  import Dialog from "../ui/Dialog.svelte";
  import ForgetToo from "./ForgetToo.svelte";
  import Menu from "../ui/Menu.svelte";
  import MoveDialog from "./MoveDialog.svelte";
  import OpenToMembers from "./OpenToMembers.svelte";
  import ViewSwitch from "./ViewSwitch.svelte";

  let {
    id,
    masked,
    reading = false,
    onview,
    gone = false,
  }: { id: number; masked: number; onview: (veiled: boolean) => void; /** There is nothing to act on. */ gone?: boolean; /** Its messages are not there yet. */ reading?: boolean } = $props();

  const t = $derived(i18n.t.thread);
  const listed = $derived(chats.find(id));
  const head = $derived(chats.current?.id === id ? chats.current.head : null);
  /** A member who never wrote here does not have it in their list. */
  const item = $derived(listed ?? head);
  const shared = $derived(head?.shared ?? listed?.shared ?? false);
  const keeper = $derived(head?.keeper ?? true);
  const project = $derived(projects.find(item?.project_id));
  const closed = $derived(projects.isClosed(item?.project_id));
  let dialog = $state<"rename" | "remove" | "move" | null>(null);
  let title = $state("");
  let forget = $state(false);
  let busy = $state(false);

  async function rename() {
    if (busy) return;
    busy = true;
    try {
      if (title.trim()) await chats.rename(id, title.trim());
      dialog = null;
    } catch (error) {
      toasts.fail(error);
    } finally {
      busy = false;
    }
  }
</script>

<header>
  <div class="title">
    <h1 title={item?.title}>{item?.title ?? t.label}</h1>
    {#if !gone}
      <p class="truncate">
        {#if project}<a href="#/projects/{project.id}">{i18n.t.projects.inProject(project.name)}</a>,
        {:else if closed}{i18n.t.projects.closed},{/if}
        <span aria-live="polite">{view.veiled ? i18n.t.view.veiledCaption : masked ? i18n.t.composer.found(masked) : reading ? i18n.t.common.loading : i18n.t.composer.nothing}{memory.on && memory.without(id) ? `, ${i18n.t.memory.without}` : ""}</span>
      </p>
    {/if}
  </div>
  {#if !gone}
    {#if shared || (keeper && project?.shared)}<OpenToMembers {id} {shared} {keeper} />{/if}
    <ViewSwitch veiled={view.veiled} onchange={onview} />
    {#if keeper}<Menu
      label={i18n.t.common.more}
      items={[
        {
          label: t.rename,
          icon: Pencil,
          onselect: () => {
            title = item?.title ?? "";
            dialog = "rename";
          },
        },
        {
          label: listed?.favorite ? t.unfavorite : t.favorite,
          icon: listed?.favorite ? StarOff : Star,
          onselect: () => void chats.setFavorite(id, !listed?.favorite).catch((error) => toasts.fail(error)),
        },
        ...(!shared && (projects.list?.length || item?.project_id)
          ? [{ label: i18n.t.projects.move, icon: FolderInput, onselect: () => (dialog = "move") }]
          : []),
        { label: t.remove, icon: Trash2, danger: true, onselect: () => {
            forget = false;
            dialog = "remove";
          } },
      ]}
    />{/if}
  {/if}
</header>

{#if dialog === "rename"}
  <Dialog title={t.rename} onclose={() => (dialog = null)}>
    <form
      class="stack"
      onsubmit={(event) => {
        event.preventDefault();
        void rename();
      }}
    >
      <!-- svelte-ignore a11y_autofocus -->
      <input class="input" aria-label={t.renameLabel} bind:value={title} maxlength="120" autofocus />
      <button class="btn btn-main" type="submit" disabled={busy || !title.trim()}>{i18n.t.common.save}</button>
    </form>
  </Dialog>
{:else if dialog === "move"}
  <MoveDialog {id} onclose={() => (dialog = null)} />
{:else if dialog === "remove"}
  <Confirm
    title={t.removeConfirm}
    help={shared ? i18n.t.together.removeHelp : t.removeHelp}
    onconfirm={async () => {
      await chats.remove(id, forget);
      router.go("#/");
    }}
    onclose={() => (dialog = null)}
  >
    <ForgetToo chats={new Set([id])} bind:checked={forget} />
  </Confirm>
{/if}

<style>
  header {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 64px;
    padding: 10px 12px 10px 24px;
    border-bottom: 1px solid var(--line);
  }
  .title {
    flex: 1;
    min-width: 0;
  }
  h1 {
    font-size: 0.9375rem;
    font-weight: 620;
    line-height: 1.35;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  p {
    color: var(--ink-2);
    font-size: var(--text-s);
  }
  @media (max-width: 900px) {
    header {
      min-height: 56px;
      padding: 8px 6px 8px 56px;
    }
  }
  /* Two lines say more than the first three letters. */
  @media (max-width: 560px) {
    h1 {
      display: -webkit-box;
      font-size: var(--text-ui);
      line-height: 1.25;
      overflow-wrap: anywhere;
      text-wrap: wrap;
      white-space: normal;
      -webkit-box-orient: vertical;
      -webkit-line-clamp: 2;
      line-clamp: 2;
    }
  }
</style>
