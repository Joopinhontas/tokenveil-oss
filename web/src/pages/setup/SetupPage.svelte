<script lang="ts">
  import { Check } from "lucide";
  import PasswordForm from "../../components/PasswordForm.svelte";
  import Icon from "../../components/ui/Icon.svelte";
  import Logo from "../../components/ui/Logo.svelte";
  import Notice from "../../components/ui/Notice.svelte";
  import { setup } from "../../lib/api/endpoints";
  import type { SetupStep } from "../../lib/api/types";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { session } from "../../lib/state/session.svelte";
  import { toasts } from "../../lib/state/toasts.svelte";
  import AdminStep from "./AdminStep.svelte";
  import CheckStep from "./CheckStep.svelte";
  import ProviderStep from "./ProviderStep.svelte";
  import SignInStep from "./SignInStep.svelte";
  import ToolsStep from "./ToolsStep.svelte";

  /** First opening of a new server. It starts again at the step where it was left. */
  let { onfinish = () => void session.start() }: { onfinish?: () => void } = $props();

  const t = $derived(i18n.t.setup);
  const STEPS: SetupStep[] = ["admin", "provider", "signin", "tools", "check"];
  const titles = $derived<Record<SetupStep, string>>({
    admin: t.adminTitle,
    provider: t.providerTitle,
    signin: t.signinTitle,
    tools: t.toolsTitle,
    check: t.checkTitle,
  });
  /** Follows the server, which is asked again after a sign-in. */
  let step = $derived<SetupStep>(session.setup?.step ?? "admin");
  /** Left halfway, and opened again without a session. */
  const stranger = $derived(step !== "admin" && !session.account);
  const index = $derived(STEPS.indexOf(step));
  const plainHttp = location.protocol === "http:" && !["localhost", "127.0.0.1"].includes(location.hostname);
  let heading = $state<HTMLElement>();

  async function next() {
    const following = STEPS[index + 1]!;
    try {
      if (step === "admin") await session.identify();
      else await setup.move(following);
    } catch (error) {
      toasts.fail(error);
      return;
    }
    step = following;
    queueMicrotask(() => heading?.focus());
  }
</script>

<main>
  <div class="tint" aria-hidden="true"></div>
  <div class="window" class:wide={step === "check"}>
    <header>
      <Logo size={22} />
      <ol aria-label={t.title}>
        {#each STEPS as item, position (item)}
          <li class:done={position < index} aria-current={item === step ? "step" : undefined}>
            <span>{#if position < index}<Icon of={Check} size={13} />{:else}{position + 1}{/if}</span>{t.steps[item]}
          </li>
        {/each}
      </ol>
      <p class="short">{t.step(index + 1, STEPS.length)}</p>
    </header>
    <section>
      <h1 tabindex="-1" bind:this={heading}>{stranger ? t.resumeTitle : titles[step]}</h1>
      {#if plainHttp && step === "admin"}
        <Notice kind="error" title={t.plainHttp}>{t.plainHttpHelp}</Notice>
      {/if}
      {#if stranger}
        <p>{t.resume}</p>
        <PasswordForm />
      {:else if step === "admin"}
        <AdminStep ondone={next} />
      {:else if step === "provider"}
        <ProviderStep ondone={next} />
      {:else if step === "signin"}
        <SignInStep ondone={next} />
      {:else if step === "tools"}
        <ToolsStep ondone={next} />
      {:else}
        <CheckStep ondone={onfinish} />
      {/if}
    </section>
  </div>
</main>

<style>
  main {
    position: relative;
    display: grid;
    align-content: safe center;
    justify-items: center;
    height: 100%;
    padding: 24px;
    overflow: auto;
  }
  .tint {
    position: fixed;
    inset: 0;
  }
  .window {
    position: relative;
    width: 100%;
    max-width: 600px;
    border: 1px solid var(--edge);
    border-radius: var(--r-sheet);
    outline: 12px solid var(--ground);
    background: var(--sheet);
  }
  .wide {
    max-width: 820px;
  }
  header {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 12px 20px;
    padding: 18px 28px;
    border-bottom: 1px solid var(--line);
  }
  ol {
    display: flex;
    gap: 18px;
    padding: 0;
    list-style: none;
  }
  li {
    display: flex;
    align-items: center;
    gap: 6px;
    color: var(--ink-3);
    font-size: var(--text-s);
  }
  li span {
    display: inline-grid;
    place-items: center;
    min-width: 13px;
    font-variant-numeric: tabular-nums;
  }
  .done {
    color: var(--ink-2);
  }
  li[aria-current] {
    color: var(--ink);
    font-weight: 660;
  }
  .short {
    display: none;
    color: var(--ink-2);
    font-size: var(--text-s);
  }
  section {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 20px;
    padding: 28px;
  }
  h1 {
    font-size: var(--text-xl);
    font-stretch: 118%;
    font-weight: 650;
    letter-spacing: -0.02em;
    line-height: 1.2;
    outline: none;
    text-wrap: balance;
  }
  @media (max-width: 640px) {
    main {
      padding: 16px;
    }
    .window {
      outline-width: 8px;
    }
    header,
    section {
      padding-right: 18px;
      padding-left: 18px;
    }
    ol {
      display: none;
    }
    .short {
      display: block;
    }
  }
</style>
