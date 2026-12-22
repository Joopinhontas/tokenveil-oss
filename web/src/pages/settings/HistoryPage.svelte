<script lang="ts">
  import { SvelteSet } from "svelte/reactivity";
  import ForgetToo from "../../components/chat/ForgetToo.svelte";
  import Confirm from "../../components/ui/Confirm.svelte";
  import Page from "../../components/ui/Page.svelte";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { chats } from "../../lib/state/chats.svelte";
  import { formatDate } from "../../lib/util/time";

  const t = $derived(i18n.t.history);
  const chosen = new SvelteSet<number>();
  let filter = $state("");
  let confirming = $state(false);
  let forget = $state(false);
  const shown = $derived(chats.list.filter((item) => item.title.toLowerCase().includes(filter.trim().toLowerCase())));
</script>

<Page title={t.title} intro={chats.list.length ? t.intro(chats.list.length) : undefined}>
  {#if chats.list.length}
    <div class="stack">
      <input class="input" type="search" aria-label={t.filter} placeholder={t.filter} bind:value={filter} />
      <div class="bar">
        <label class="check">
          <input
            type="checkbox"
            checked={shown.length > 0 && shown.every((item) => chosen.has(item.id))}
            indeterminate={chosen.size > 0 && !shown.every((item) => chosen.has(item.id))}
            onchange={(event) => {
              for (const item of shown) if (event.currentTarget.checked) chosen.add(item.id); else chosen.delete(item.id);
            }}
          />
          {chosen.size ? t.selected(chosen.size) : i18n.t.terms.selectAll}
        </label>
        <button class="btn btn-danger btn-small" type="button" disabled={!chosen.size} onclick={() => {
          forget = false;
          confirming = true;
        }}>
          {t.remove}
        </button>
      </div>
      <ul class="lines" role="list">
        {#each shown as item (item.id)}
          <li>
            <input
              type="checkbox"
              aria-label={item.title}
              checked={chosen.has(item.id)}
              onchange={(event) => (event.currentTarget.checked ? chosen.add(item.id) : chosen.delete(item.id))}
            />
            <a class="grow" href="#/c/{item.id}">{item.title}</a>
            <span class="hint">{formatDate(item.created_at)}</span>
          </li>
        {/each}
      </ul>
    </div>
  {:else}
    <p class="hint">{t.empty}</p>
  {/if}
</Page>

{#if confirming}
  <Confirm
    title={t.removeConfirm(chosen.size)}
    help={i18n.t.thread.removeHelp}
    onconfirm={async () => {
      for (const id of [...chosen]) {
        await chats.remove(id, forget);
        chosen.delete(id);
      }
    }}
    onclose={() => (confirming = false)}
  >
    <ForgetToo chats={chosen} bind:checked={forget} />
  </Confirm>
{/if}

<style>
  .bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }
  .check {
    align-items: center;
  }
  .check input {
    margin: 0;
  }
  li input {
    flex: none;
    width: 17px;
    height: 17px;
    margin: 0;
  }
  a {
    overflow-wrap: anywhere;
    text-decoration: none;
  }
  a:hover {
    text-decoration: underline;
  }
  .hint {
    white-space: nowrap;
  }
</style>
