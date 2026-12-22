<script lang="ts">
  import { i18n } from "../../lib/i18n/index.svelte";
</script>

<span class="dot" title={i18n.t.together.unread}></span><span class="sr-only">{i18n.t.together.unread}</span>

<style>
  .dot {
    display: inline-block;
    width: 8px;
    height: 8px;
    margin-right: 8px;
    border-radius: 50%;
    background: var(--ink);
    vertical-align: 1px;
  }
</style>
