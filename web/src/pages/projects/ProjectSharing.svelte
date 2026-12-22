<script lang="ts">
  import { X } from "lucide";
  import Async from "../../components/ui/Async.svelte";
  import Dialog from "../../components/ui/Dialog.svelte";
  import Icon from "../../components/ui/Icon.svelte";
  import Notice from "../../components/ui/Notice.svelte";
  import { projects } from "../../lib/api/endpoints";
  import type { ProjectMembers, ProjectRight } from "../../lib/api/types";
  import { describeError } from "../../lib/i18n/errors";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { Resource } from "../../lib/state/resource.svelte";
  import { toasts } from "../../lib/state/toasts.svelte";

  let { id, onclose, onsaved }: { id: number; onclose: () => void; onsaved: () => void } = $props();

  const t = $derived(i18n.t.projects);
  const members = new Resource(() => projects.members(id));
  let person = $state("");
  let problem = $state("");
  let adding = $state(false);

  let last = 0;
  let before: Promise<unknown> = Promise.resolve();

  /** The whole list leaves each time: one after the other, each from what the one before it left. */
  async function save(next: ProjectMembers): Promise<boolean> {
    const turn = ++last;
    problem = "";
    members.value = next;
    const sending = before.then(() => projects.setMembers(id, next));
    before = sending.catch(() => undefined);
    try {
      const kept = await sending;
      if (turn === last) members.value = kept;
      onsaved();
      return true;
    } catch (error) {
      problem = describeError(error);
      // Puts the list back on what the server kept.
      if (turn === last) await members.load();
      return false;
    }
  }

  async function add(event: SubmitEvent, current: ProjectMembers) {
    event.preventDefault();
    const username = person.trim();
    if (!username || adding) return;
    if (current.members.some((member) => member.username.toLowerCase() === username.toLowerCase())) {
      problem = t.alreadyMember(username);
      return;
    }
    adding = true;
    if (await save({ ...current, members: [...current.members, { username, role: "use" }] })) {
      person = "";
      toasts.show(t.personAdded(username));
    }
    adding = false;
  }
  const asRight = (value: string) => (value === "none" ? null : (value as ProjectRight));
</script>

<Dialog title={t.share} {onclose}>
  <Notice>{t.shareNotice}</Notice>
  <Async of={members}>
    {#snippet children(current)}
      <form onsubmit={(event) => void add(event, current)}>
        <input class="input" aria-label={t.person} placeholder={t.person} bind:value={person} autocapitalize="none" spellcheck="false" required />
        <button class="btn" type="submit" disabled={adding || !person.trim()}>{t.add}</button>
      </form>
      {#if problem}<Notice kind="error">{problem}</Notice>{/if}
      <ul class="lines" role="list">
        <li>
          <span class="grow name">{t.everyone}</span>
          <select
            class="input"
            aria-label={t.everyone}
            value={current.everyone ?? "none"}
            onchange={(event) => void save({ ...current, everyone: asRight(event.currentTarget.value) })}
          >
            {#each Object.entries(t.rights) as [value, label] (value)}<option {value}>{label}</option>{/each}
          </select>
        </li>
        {#each current.members as member (member.username)}
          {@const others = current.members.filter((other) => other !== member)}
          <li>
            <span class="grow name">{member.username}</span>
            <select
              class="input"
              aria-label={member.username}
              value={member.role}
              onchange={(event) => {
                const role = event.currentTarget.value as ProjectRight;
                void save({ ...current, members: current.members.map((p) => (p === member ? { ...p, role } : p)) });
              }}
            >
              <option value="use">{t.rights.use}</option>
              <option value="edit">{t.rights.edit}</option>
            </select>
            <button
              class="icon-btn"
              type="button"
              aria-label={t.removePerson(member.username)}
              onclick={() => void save({ ...current, members: others })}><Icon of={X} size={16} /></button
            >
          </li>
        {/each}
      </ul>
    {/snippet}
  </Async>
</Dialog>

<style>
  .name {
    font-weight: 560;
    overflow-wrap: anywhere;
  }
  select {
    width: auto;
  }
  form {
    display: flex;
    gap: 8px;
  }
</style>
