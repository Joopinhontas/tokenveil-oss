<script lang="ts">
  import { plain } from "../components/chat/plain";
  import ViewSwitch from "../components/chat/ViewSwitch.svelte";
  import PasswordForm from "../components/PasswordForm.svelte";
  import Logo from "../components/ui/Logo.svelte";
  import Notice from "../components/ui/Notice.svelte";
  import { auth } from "../lib/api/endpoints";
  import { explainCode } from "../lib/i18n/errors";
  import { i18n } from "../lib/i18n/index.svelte";
  import { session } from "../lib/state/session.svelte";
  import { view } from "../lib/state/view.svelte";
  import { align } from "../lib/tokens/align";

  const t = $derived(i18n.t.login);
  const sso = $derived(session.methods?.oidc ?? null);
  const withPassword = $derived(session.methods?.password ?? true);
  const sample = $derived(align(t.sampleMasked, t.sample) ?? []);

  /** The server sends people back here when the company sign-in failed. */
  const refusal = takeRefusal();
  const refused = $derived(refusal && (explainCode(refusal) ?? i18n.t.errors.codes.sso_unavailable));

  function takeRefusal(): string | null {
    const code = new URLSearchParams(location.search).get("error");
    if (code) history.replaceState(null, "", `/${location.hash}`);
    return code;
  }
</script>

<main>
  <div class="tint" aria-hidden="true"></div>
  <div class="window">
    <section>
      <Logo size={26} />
      <h1 class="sr-only">{t.title}</h1>
      {#if session.expired}<Notice>{t.expired}</Notice>{/if}
      {#if refused}<Notice kind="error">{refused}</Notice>{/if}
      {#if sso}
        <a class="btn btn-main" href={auth.oidcStart}>{t.sso(sso.name)}</a>
        {#if withPassword}<p class="or">{t.or}</p>{/if}
      {/if}
      {#if withPassword}
        <PasswordForm main={!sso} />
      {/if}
    </section>
    <aside data-view={view.veiled ? "veiled" : "real"}>
      <h2>{t.promise}</h2>
      <p class="sample" use:plain={sample}></p>
      <ViewSwitch veiled={view.veiled} onchange={(veiled) => view.set(veiled)} />
    </aside>
  </div>
</main>

<style>
  main {
    position: relative;
    display: grid;
    place-items: center;
    height: 100%;
    padding: 24px;
    overflow: auto;
  }
  .tint {
    position: fixed;
    inset: 0;
  }
  /* The window of the envelope: the sheet is seen through it. */
  .window {
    position: relative;
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    width: 100%;
    max-width: 800px;
    border: 1px solid var(--edge);
    border-radius: var(--r-sheet);
    outline: 12px solid var(--ground);
    background: var(--sheet);
    overflow: hidden;
  }
  section {
    display: grid;
    gap: 22px;
    align-content: center;
    padding: 40px 36px;
  }
  .or {
    color: var(--ink-3);
    text-align: center;
  }
  aside {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    justify-content: center;
    padding: 40px 36px;
    border-left: 1px solid var(--line);
    background: var(--sunk);
    view-transition-name: sheet;
  }
  aside[data-view="veiled"] {
    background: var(--veiled);
  }
  h2 {
    font-size: var(--text-xl);
    font-stretch: 118%;
    font-weight: 650;
    letter-spacing: -0.02em;
    line-height: 1.2;
  }
  .sample {
    min-height: 7.2em;
    margin: 20px 0 8px;
    font-size: var(--text-body);
    line-height: 1.8;
    overflow-wrap: anywhere;
  }
  @media (max-width: 760px) {
    main {
      padding: 20px 16px;
      place-items: start center;
    }
    .window {
      grid-template-columns: minmax(0, 1fr);
      outline-width: 8px;
    }
    section,
    aside {
      padding: 28px 22px;
    }
    aside {
      border-top: 1px solid var(--line);
      border-left: 0;
    }
    .sample {
      min-height: 5.4em;
    }
  }
</style>
