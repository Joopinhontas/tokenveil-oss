<script lang="ts">
  import Field from "../../components/ui/Field.svelte";
  import Page from "../../components/ui/Page.svelte";
  import Section from "../../components/ui/Section.svelte";
  import Segmented from "../../components/ui/Segmented.svelte";
  import Switch from "../../components/ui/Switch.svelte";
  import { i18n, LANGUAGES, type Lang } from "../../lib/i18n/index.svelte";
  import { session } from "../../lib/state/session.svelte";
  import { toasts } from "../../lib/state/toasts.svelte";
  import PasswordChange from "./PasswordChange.svelte";

  const t = $derived(i18n.t.general);
  const prefs = $derived(session.prefs);
  let name = $state(session.prefs.display_name ?? "");

  function set(changes: Record<string, string | boolean>) {
    session.setPrefs(changes).catch((error) => toasts.fail(error));
  }
  function speak(lang: Lang) {
    void i18n.use(lang);
    set({ language: lang });
  }
  async function saveName() {
    if (name.trim() === (prefs.display_name ?? "")) return;
    try {
      await session.setPrefs({ display_name: name.trim() });
      toasts.show(i18n.t.common.saved);
    } catch (error) {
      toasts.fail(error);
    }
  }
</script>

<Page title={t.title}>
  <div class="stack">
    <Field label={t.displayName}>
      {#snippet children(field)}
        <input
          class="input name"
          {...field}
          bind:value={name}
          maxlength="60"
          autocomplete="name"
          onblur={saveName}
          onkeydown={(event) => event.key === "Enter" && saveName()}
        />
      {/snippet}
    </Field>
    <Field label={t.language}>
      {#snippet children(field)}
        <select class="input name" {...field} value={i18n.lang} onchange={(event) => speak(event.currentTarget.value as Lang)}>
          {#each Object.entries(LANGUAGES) as [lang, { name }] (lang)}<option value={lang} {lang}>{name}</option>{/each}
        </select>
      {/snippet}
    </Field>
    <div class="pair">
      <span>{t.theme}</span>
      <Segmented
        label={t.theme}
        value={prefs.theme === "dark" || prefs.theme === "light" ? prefs.theme : "auto"}
        options={[
          { value: "auto", label: t.themes.auto },
          { value: "light", label: t.themes.light },
          { value: "dark", label: t.themes.dark },
        ]}
        onchange={(theme) => set({ theme })}
      />
    </div>
  </div>

  <Section title={t.protection}>
    <div class="stack">
      <Switch
        label={t.anonymizeDefault}
        help={t.anonymizeDefaultHelp}
        checked={prefs.anonymize_default !== "false"}
        onchange={(value) => set({ anonymize_default: value })}
      />
      <Switch
        label={t.autoPreview}
        help={t.autoPreviewHelp}
        checked={prefs.auto_preview !== "false"}
        onchange={(value) => set({ auto_preview: value })}
      />
    </div>
  </Section>

  {#if session.account?.source === "local"}<PasswordChange />{/if}
</Page>

<style>
  .name {
    max-width: 340px;
  }
  .pair {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }
  .pair > span {
    font-weight: 580;
  }
</style>
