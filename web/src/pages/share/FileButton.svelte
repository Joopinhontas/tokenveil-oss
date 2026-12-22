<script lang="ts">
  import { FileUp } from "lucide";
  import Icon from "../../components/ui/Icon.svelte";

  /** Chooses one file. The person can also drop it anywhere on the page. */
  let {
    label,
    accept,
    disabled = false,
    onfile,
  }: { label: string; accept: string; disabled?: boolean; onfile: (file: File) => void } = $props();
  let picker: HTMLInputElement;
</script>

<button class="btn" type="button" {disabled} onclick={() => picker.click()}><Icon of={FileUp} size={16} />{label}</button>
<input
  bind:this={picker}
  type="file"
  hidden
  {accept}
  onchange={(event) => {
    const file = event.currentTarget.files?.[0];
    // The same file, corrected, can be chosen again.
    event.currentTarget.value = "";
    if (file) onfile(file);
  }}
/>
