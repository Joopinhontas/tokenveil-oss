<script lang="ts" module>
  export type SealState = "masked" | "nothing" | "bare" | "failed" | "pending";
</script>

<script lang="ts">
  /** The mark in the margin: how many values were masked. The hatching is defined once, in App.svelte. */
  let { state, count = 0, size = 34 }: { state: SealState; count?: number | ""; size?: number } = $props();
</script>

<svg class="seal {state}" width={size} height={(size * 26) / 34} viewBox="0 0 34 26" aria-hidden="true">
  {#if state === "bare"}
    <path class="edge" d="M14 1H8L1 13l7 12h6M20 1h6l7 12-7 12h-6" />
    <path class="sign" d="M17 7.5v7M17 18.4v.2" />
  {:else}
    <path class="body" d="M8 1h18l7 12-7 12H8L1 13z" />
    {#if state === "masked"}
      <path class="texture" d="M8 1h18l7 12-7 12H8L1 13z" fill="url(#seal-hatch)" />
      <path class="plate" d="M11.5 5h11l4.6 8-4.6 8h-11l-4.6-8z" />
      <text x="17" y="17.3" text-anchor="middle">{count}</text>
    {:else if state === "failed"}
      <path class="sign" d="m11.5 8.5 11 9M22.5 8.5l-11 9" />
    {:else if state === "nothing"}
      <path class="dash" d="M13 13h8" />
    {/if}
  {/if}
</svg>

<style>
  .body {
    fill: none;
    stroke: var(--edge);
    stroke-width: 1.25;
  }
  .masked .body,
  .masked .plate {
    fill: var(--veil-solid);
    stroke: none;
  }
  text {
    fill: #fff;
    font-size: 12px;
    font-stretch: 84%;
    font-weight: 680;
    font-variant-numeric: tabular-nums;
  }
  .dash {
    stroke: var(--edge);
    stroke-width: 1.5;
  }
  .edge,
  .sign {
    fill: none;
    stroke: var(--bare);
    stroke-width: 1.75;
    stroke-linecap: round;
  }
  .sign {
    stroke-width: 2.1;
  }
  .failed .body {
    stroke: var(--bare);
  }
  .pending .body {
    stroke-dasharray: 5 4;
    animation: march 900ms linear infinite;
  }
  @keyframes march {
    to {
      stroke-dashoffset: -9;
    }
  }
</style>
