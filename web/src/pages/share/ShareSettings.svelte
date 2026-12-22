<script lang="ts">
  import Field from "../../components/ui/Field.svelte";
  import Switch from "../../components/ui/Switch.svelte";
  import { i18n } from "../../lib/i18n/index.svelte";
  import type { ShareOptions } from "../../lib/state/elsewhere.svelte";

  /** What nobody needs the first time: name, duration, export. */
  let { options = $bindable() }: { options: ShareOptions } = $props();
  const t = $derived(i18n.t.share);
</script>

<details>
  <summary>{t.options}</summary>
  <div class="stack">
    <div class="pair">
      <Field label={t.titleLabel} optional>
        {#snippet children(field)}
          <input class="input" {...field} bind:value={options.title} placeholder={t.titlePlaceholder} maxlength="120" />
        {/snippet}
      </Field>
      <Field label={t.expires}>
        {#snippet children({ readonly: _, ...field })}
          <select class="input" {...field} bind:value={options.expires}>
            {#each Object.entries(t.expiresOptions) as [value, label] (value)}<option {value}>{label}</option>{/each}
          </select>
        {/snippet}
      </Field>
    </div>
    <Switch label={t.exportable} checked={options.exportable} onchange={(value) => (options.exportable = value)} />
  </div>
</details>

<style>
  summary {
    width: fit-content;
    padding: 6px 0;
    font-weight: 560;
    cursor: pointer;
  }
  details[open] summary {
    margin-bottom: 12px;
  }
  .pair {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(220px, 1fr));
    gap: 16px;
  }
</style>
