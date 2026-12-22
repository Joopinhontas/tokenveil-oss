<script lang="ts">
  let { size = 22, word = true }: { size?: number; word?: boolean } = $props();
</script>

<span class="logo">
  <svg width={(size * 30) / 22} height={size} viewBox="0 0 30 22" fill="none" aria-hidden="true">
    <path d="M8.5 2.5 2 11l6.5 8.5M21.5 2.5 28 11l-6.5 8.5" stroke="currentColor" stroke-width="2.6" />
    <path class="veil" d="m9.6 14.4 4.2-6.8M13 14.4l4.2-6.8M16.4 14.4l4.2-6.8" stroke-width="2.1" />
  </svg>
  {#if word}<span class="word">TokenVeil</span>{/if}
</span>

<style>
  .logo {
    display: inline-flex;
    align-items: center;
    gap: 9px;
  }
  .veil {
    stroke: var(--veil);
  }
  .word {
    font-size: 1.0625rem;
    font-stretch: 118%;
    font-weight: 680;
    letter-spacing: -0.015em;
  }
</style>
