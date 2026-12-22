<script lang="ts">
  import { i18n } from "../lib/i18n/index.svelte";
  import { familyOf } from "../lib/tokens/families";

  /** How many values of each type: "Personne × 3, IBAN", with the hatching of the family. A name of type has no plural. */
  let { counts }: { counts: Record<string, number> } = $props();

  const entries = $derived(Object.entries(counts).sort((a, b) => b[1] - a[1]));
</script>

<span class="counts">
  {#each entries as [type, count] (type)}
    <span class="item"><i class="tk" data-family={familyOf(type)}></i>{i18n.type(type)}{#if count > 1}<b class="num">× {count}</b>{/if}</span>
  {/each}
</span>

<style>
  .counts {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 14px;
  }
  .item {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    white-space: nowrap;
  }
  b {
    font-weight: 660;
  }
  i {
    width: 13px;
    height: 11px;
    background-color: var(--veil-solid);
    background-image: var(--cap);
    clip-path: polygon(25% 0, 75% 0, 100% 50%, 75% 100%, 25% 100%, 0 50%);
    cursor: auto;
  }
</style>
