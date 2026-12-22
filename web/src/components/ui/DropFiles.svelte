<script lang="ts">
  /** Takes files dropped anywhere on the page, so that nobody has to aim. */
  let {
    accepts = true,
    over = $bindable(false),
    onfiles,
  }: { accepts?: boolean; over?: boolean; onfiles: (files: File[]) => void } = $props();

  // Entering a child leaves its parent: only the count says when they left.
  let inside = 0;

  function count(change: number) {
    inside = Math.max(0, inside + change);
    over = inside > 0;
  }
  const carries = (event: DragEvent) => accepts && event.dataTransfer?.types.includes("Files");
</script>

<svelte:window
  ondragenter={(event) => carries(event) && count(1)}
  ondragleave={() => count(-1)}
  ondragover={(event) => {
    if (!carries(event)) return;
    event.preventDefault();
    event.dataTransfer!.dropEffect = "copy";
  }}
  ondrop={(event) => {
    count(-inside);
    if (!accepts || !event.dataTransfer?.files.length) return;
    event.preventDefault();
    onfiles([...event.dataTransfer.files]);
  }}
/>
