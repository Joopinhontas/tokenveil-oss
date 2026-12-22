<script lang="ts">
  import { Check } from "lucide";
  import type { Snippet } from "svelte";
  import Icon from "../../components/ui/Icon.svelte";
  import { i18n } from "../../lib/i18n/index.svelte";

  /** One step of the round trip. What comes next stays announced, but quiet. */
  let {
    number,
    title,
    status,
    children,
  }: { number: number; title: string; status: "done" | "current" | "next"; children?: Snippet } = $props();
</script>

<li class={status} aria-current={status === "current" ? "step" : undefined}>
  <span class="mark" aria-hidden="true">
    {#if status === "done"}<Icon of={Check} size={14} />{:else}{number}{/if}
  </span>
  <div class="body">
    <h2>{title}{#if status === "done"}<span class="sr-only">, {i18n.t.share.stepDone}</span>{/if}</h2>
    {@render children?.()}
  </div>
</li>

<style>
  li {
    position: relative;
    display: grid;
    grid-template-columns: 28px minmax(0, 1fr);
    gap: 14px;
    padding-bottom: 28px;
  }
  /* The thread that ties the steps together. */
  li:not(:last-child)::before {
    content: "";
    position: absolute;
    top: 32px;
    bottom: 2px;
    left: 13.5px;
    border-left: 1px solid var(--line);
  }
  .mark {
    display: grid;
    place-items: center;
    width: 28px;
    height: 26px;
    background: var(--ink);
    color: var(--on-ink);
    clip-path: polygon(22% 0, 78% 0, 100% 50%, 78% 100%, 22% 100%, 0 50%);
    font-size: var(--text-s);
    font-weight: 650;
  }
  .next .mark {
    background: var(--line);
    color: var(--ink-2);
  }
  .body {
    display: grid;
    gap: 14px;
    justify-items: start;
  }
  h2 {
    font-size: var(--text-body);
    font-weight: 620;
    line-height: 26px;
  }
  .next h2 {
    color: var(--ink-2);
    font-weight: 500;
  }
  @media (max-width: 560px) {
    li {
      gap: 10px;
    }
  }
</style>
