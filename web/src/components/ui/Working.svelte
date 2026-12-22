<script lang="ts">
  import { LoaderCircle } from "lucide";
  import Icon from "./Icon.svelte";

  /** Something that takes a moment, such as reading a file. */
  let { label }: { label: string } = $props();
</script>

<p role="status"><span class="spin"><Icon of={LoaderCircle} size={16} /></span>{label}</p>

<style>
  p {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--ink-2);
    overflow-wrap: anywhere;
  }
  .spin {
    display: flex;
    animation: turn 1s linear infinite;
  }
  @keyframes turn {
    to {
      transform: rotate(1turn);
    }
  }
</style>
