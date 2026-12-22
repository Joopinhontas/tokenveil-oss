<script lang="ts">
  import { router } from "../lib/state/router.svelte";
  import ProjectList from "./projects/ProjectList.svelte";
  import ProjectView from "./projects/ProjectView.svelte";

  const open = $derived(router.path[1]);
</script>

{#if open}
  {#key open}<ProjectView id={Number(open)} />{/key}
{:else}
  <ProjectList />
{/if}
