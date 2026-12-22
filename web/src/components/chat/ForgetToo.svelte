<script lang="ts">
  import { i18n } from "../../lib/i18n/index.svelte";
  import { memory } from "../../lib/state/memory.svelte";

  /** Beside the deletion of conversations: what the person kept from them. */
  let { chats, checked = $bindable() }: { chats: ReadonlySet<number>; checked: boolean } = $props();

  const count = $derived(memory.from(chats));
  if (memory.offered) void memory.load();
</script>

{#if count}
  <label class="check"><input type="checkbox" bind:checked />{i18n.t.memory.forgetToo(count)}</label>
{/if}
