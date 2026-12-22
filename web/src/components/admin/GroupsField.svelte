<script lang="ts">
  import { untrack } from "svelte";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { toLines } from "../../lib/util/text";
  import Field from "../ui/Field.svelte";
  import Segmented from "../ui/Segmented.svelte";

  /** Everyone, or a list of groups. An empty list means everyone. */
  let { groups = $bindable(), label }: { groups: string[]; label: string } = $props();

  const t = $derived(i18n.t.contract);
  let limited = $state(untrack(() => groups.length > 0));
  let text = $state(untrack(() => groups.join("\n")));
</script>

<div class="groups">
  <p>{label}</p>
  <div>
    <Segmented
      {label}
      value={limited ? "some" : "all"}
      options={[
        { value: "all", label: i18n.t.common.everyone },
        { value: "some", label: t.onlyGroups },
      ]}
      onchange={(value) => {
        limited = value === "some";
        groups = limited ? toLines(text) : [];
      }}
    />
  </div>
  {#if limited}
    <Field label={t.groups} help={t.groupsHelp}>
      {#snippet children(field)}
        <textarea
          class="input"
          rows="3"
          {...field}
          bind:value={() => text, (value) => ((text = value), (groups = toLines(value)))}
          spellcheck="false"
          required
        ></textarea>
      {/snippet}
    </Field>
  {/if}
</div>

<style>
  .groups {
    display: grid;
    gap: 8px;
  }
  p {
    font-weight: 580;
  }
</style>
