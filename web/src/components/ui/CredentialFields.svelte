<script lang="ts">
  import { i18n } from "../../lib/i18n/index.svelte";
  import { isOptional, type ProviderField } from "../../lib/providers";
  import Field from "./Field.svelte";

  let {
    provider,
    fields,
    values = $bindable(),
  }: { provider: string; fields: ProviderField[]; values: Record<string, string> } = $props();
</script>

{#each fields as item (item.name)}
  {@const optional = isOptional(provider, item.name)}
  <Field label={i18n.t.accounts.fields[item.name] ?? item.name} {optional}>
    {#snippet children(field)}
      {#if item.multiline}
        <textarea class="input mono" rows="5" {...field} bind:value={values[item.name]} spellcheck="false" required={!optional}></textarea>
      {:else}
        <input
          class="input"
          class:mono={item.secret}
          {...field}
          type={item.secret ? "password" : "text"}
          bind:value={values[item.name]}
          placeholder={item.placeholder}
          autocomplete="off"
          spellcheck="false"
          required={!optional}
        />
      {/if}
    {/snippet}
  </Field>
{/each}
