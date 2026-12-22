<script lang="ts">
  import { FlaskConical } from "lucide";
  import Icon from "../components/ui/Icon.svelte";
  import { i18n } from "../lib/i18n/index.svelte";
  import { leaveDemo } from "./mode";
</script>

<aside aria-label={i18n.t.setup.demo}>
  <Icon of={FlaskConical} size={16} />
  <p>{i18n.t.setup.demo}</p>
  <a href="#/demo">{i18n.t.setup.demoTitle}</a>
  <button type="button" onclick={leaveDemo}>{i18n.t.setup.demoLeave}</button>
</aside>

<style>
  aside {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 12px;
    padding: 8px 16px;
    background: var(--ink);
    color: var(--on-ink);
    font-size: var(--text-s);
  }
  p {
    flex: 1 1 260px;
    font-weight: 560;
  }
  a,
  button {
    display: inline-flex;
    align-items: center;
    min-height: 24px;
    line-height: inherit;
    color: inherit;
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  :is(a, button):focus-visible {
    outline-color: var(--on-ink);
  }
</style>
