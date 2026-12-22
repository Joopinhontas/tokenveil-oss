<script lang="ts">
  import { Eye, EyeOff } from "lucide";
  import type { HTMLInputAttributes } from "svelte/elements";
  import { i18n } from "../../lib/i18n/index.svelte";
  import Icon from "./Icon.svelte";

  /** A password that can be read back: a typing mistake must not lock anyone out. */
  let { value = $bindable(), ...input }: { value: string } & Omit<HTMLInputAttributes, "type" | "class" | "value"> = $props();

  const t = $derived(i18n.t.login);
  let visible = $state(false);
</script>

<span class="secret">
  <input class="input" {...input} bind:value type={visible ? "text" : "password"} autocapitalize="none" spellcheck="false" />
  <button class="icon-btn" type="button" aria-label={visible ? t.hide : t.show} onclick={() => (visible = !visible)}>
    <Icon of={visible ? EyeOff : Eye} size={17} />
  </button>
</span>

<style>
  .secret {
    position: relative;
    display: block;
    width: 100%;
  }
  .secret .input {
    padding-right: 48px;
  }
  .secret .icon-btn {
    position: absolute;
    top: 1px;
    right: 1px;
  }
</style>
