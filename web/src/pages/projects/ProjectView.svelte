<script lang="ts">
  import { Archive, LogOut, MessageSquarePlus, Star, StarOff, Trash2, UserRoundCheck, Users } from "lucide";
  import Async from "../../components/ui/Async.svelte";
  import Confirm from "../../components/ui/Confirm.svelte";
  import Menu from "../../components/ui/Menu.svelte";
  import Icon from "../../components/ui/Icon.svelte";
  import Page from "../../components/ui/Page.svelte";
  import Section from "../../components/ui/Section.svelte";
  import Unread from "../../components/ui/Unread.svelte";
  import { projects } from "../../lib/api/endpoints";
  import type { Project, ProjectInput } from "../../lib/api/types";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { chats as list } from "../../lib/state/chats.svelte";
  import { memory } from "../../lib/state/memory.svelte";
  import { projects as open } from "../../lib/state/projects.svelte";
  import { Resource } from "../../lib/state/resource.svelte";
  import { router } from "../../lib/state/router.svelte";
  import { session } from "../../lib/state/session.svelte";
  import { toasts } from "../../lib/state/toasts.svelte";
  import { whileVisible } from "../../lib/util/poll";
  import { formatDate } from "../../lib/util/time";
  import GiveProject from "./GiveProject.svelte";
  import Knowledge from "./Knowledge.svelte";
  import ProjectSharing from "./ProjectSharing.svelte";

  let { id }: { id: number } = $props();

  const t = $derived(i18n.t.projects);
  const project = new Resource(() => projects.get(id));
  const chats = new Resource(() => projects.chats(id));
  let sharing = $state(false);
  let giving = $state(false);
  let removing = $state(false);
  let quitting = $state(false);
  let instructions = $state<string | null>(null);

  let saving = $state(false);

  async function change(changes: ProjectInput, done?: string): Promise<boolean> {
    try {
      project.value = await projects.update(id, changes);
      void open.load();
      if (done) toasts.show(done);
      return true;
    } catch (error) {
      toasts.fail(error);
      return false;
    }
  }

  async function saveInstructions(event: SubmitEvent) {
    event.preventDefault();
    if (saving) return;
    saving = true;
    const written = instructions ?? "";
    // What is typed meanwhile, or refused, stays in the field.
    if ((await change({ instructions: written }, t.saved)) && instructions === written) instructions = null;
    saving = false;
  }

  // What the others open, close and write.
  $effect(() => {
    if (project.value?.shared) return whileVisible(() => void chats.load());
  });

  const actions = (current: Project) => [
    { label: current.starred ? t.unstar : t.star, icon: current.starred ? StarOff : Star, onselect: () => void change({ starred: !current.starred }) },
    ...(current.role === "use"
      ? []
      : [
          {
            label: current.archived ? t.restore : t.archive,
            icon: Archive,
            onselect: () => void change({ archived: !current.archived }),
          },
        ]),
    ...(current.role === "owner"
      ? [
          { label: t.give, icon: UserRoundCheck, onselect: () => (giving = true) },
          { label: i18n.t.common.delete, icon: Trash2, danger: true, onselect: () => (removing = true) },
        ]
      : [{ label: t.quit, icon: LogOut, danger: true, onselect: () => (quitting = true) }]),
  ];
</script>

<Page title={project.value?.name ?? t.title} intro={project.value?.description}>
  {#snippet action()}
    {#if project.value}
      <div class="row">
        {#if project.value.role === "owner"}
          <button class="btn" type="button" onclick={() => (sharing = true)}><Icon of={Users} size={16} />{t.share}</button>
        {/if}
        <Menu label={i18n.t.common.more} items={actions(project.value)} />
      </div>
    {/if}
  {/snippet}
  <Async of={project}>
    {#snippet children(current)}
      {@const readOnly = current.role === "use"}
      {#if readOnly}<p class="hint">{t.readOnly}</p>{/if}

      <Section title={t.chats}>
        <div>
          <a class="btn btn-main" href="#/projects/{id}/new"><Icon of={MessageSquarePlus} size={16} />{t.newChat}</a>
        </div>
        <Async of={chats}>
          {#snippet children(items)}
            {#if items.length}
              <ul class="lines" role="list">
                {#each items as chat (chat.id)}
                  <li>
                    <a class="grow" href="#/c/{chat.id}">{#if chat.unread}<Unread />{/if}{chat.title}</a>
                    {#if chat.shared}
                      <span class="hint">{session.isMe(chat.author) ? i18n.t.together.isOpenShort : i18n.t.together.by(chat.author ?? "")}</span>
                    {/if}
                    <span class="hint">{formatDate(chat.created_at)}</span>
                  </li>
                {/each}
              </ul>
            {:else}
              <p class="hint">{t.noChat}</p>
            {/if}
          {/snippet}
        </Async>
      </Section>

      <Knowledge project={current} {readOnly} onchanged={() => void project.load()} />

      {#if !readOnly || current.instructions}
        <Section title={t.instructions} intro={t.instructionsHelp}>
          <form
            class="stack"
            onsubmit={saveInstructions}
          >
            <textarea
              class="input"
              rows="4"
              maxlength="20000"
              aria-label={t.instructions}
              placeholder={t.instructionsPlaceholder}
              readonly={readOnly}
              value={instructions ?? current.instructions}
              oninput={(event) => (instructions = event.currentTarget.value)}
            ></textarea>
            {#if instructions !== null && instructions !== current.instructions}
              <div><button class="btn btn-main" type="submit" disabled={saving}>{i18n.t.common.save}</button></div>
            {/if}
          </form>
        </Section>
      {/if}
    {/snippet}
  </Async>
  <p><a href="#/projects">{t.back}</a></p>
</Page>

{#if sharing}
  <ProjectSharing {id} onclose={() => (sharing = false)} onsaved={() => void project.load()} />
{:else if giving}
  <GiveProject
    {id}
    onclose={() => (giving = false)}
    ongiven={() => {
      void project.load();
      void open.load();
    }}
  />
{:else if quitting && project.value}
  {@const { name } = project.value}
  <Confirm
    title={t.quitConfirm(name)}
    help={t.quitHelp}
    action={t.quit}
    onconfirm={async () => {
      await projects.leave(id);
      void open.load();
      void memory.load();
      toasts.show(t.quitDone(name));
      router.go("#/projects");
    }}
    onclose={() => (quitting = false)}
  />
{:else if removing && project.value}
  <Confirm
    title={t.removeConfirm(project.value.name)}
    help={t.removeHelp}
    onconfirm={async () => {
      await projects.remove(id);
      void open.load();
      void list.load();
      router.go("#/projects");
    }}
    onclose={() => (removing = false)}
  />
{/if}
