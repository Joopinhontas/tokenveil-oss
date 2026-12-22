<script lang="ts" generics="T">
  import type { Snippet } from "svelte";
  import { describeError } from "../../lib/i18n/errors";
  import { i18n } from "../../lib/i18n/index.svelte";
  import type { Resource } from "../../lib/state/resource.svelte";
  import Notice from "./Notice.svelte";

  /** Loading, error and content of something read from the server. */
  let { of, children }: { of: Pick<Resource<T>, "value" | "error" | "load">; children: Snippet<[T]> } = $props();
</script>

{#if of.value !== undefined}
  {@render children(of.value)}
{:else if of.error !== null}
  <Notice kind="error">
    {describeError(of.error)}
    {#snippet action()}
      <button class="btn btn-small" type="button" onclick={() => of.load()}>{i18n.t.common.retry}</button>
    {/snippet}
  </Notice>
{:else}
  <div class="bones" aria-busy="true" aria-label={i18n.t.common.loading}>
    <span></span><span></span><span></span>
  </div>
{/if}

<style>
  .bones {
    display: grid;
    gap: 12px;
    animation: appear 200ms 180ms both;
  }
  .bones span {
    height: 44px;
    border-radius: var(--r-field);
    background: var(--hover);
  }
  .bones span:nth-child(2) {
    width: 84%;
  }
  .bones span:nth-child(3) {
    width: 62%;
  }
  @keyframes appear {
    from {
      opacity: 0;
    }
  }
</style>
