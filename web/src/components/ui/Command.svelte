<script lang="ts">
  import CopyButton from "./CopyButton.svelte";

  let { text }: { text: string } = $props();
</script>

<div class="command"><code>{text}</code><CopyButton {text} kind="icon" /></div>

<style>
  .command {
    display: flex;
    align-items: center;
    gap: 6px;
    max-width: 100%;
  }
  code {
    min-width: 0;
    padding: 8px 10px;
    border-radius: var(--r-field);
    background: var(--sunk);
    overflow-wrap: anywhere;
  }
</style>
