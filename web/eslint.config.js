import svelte from "eslint-plugin-svelte";
import ts from "typescript-eslint";
import svelteConfig from "./svelte.config.js";

export default ts.config(
  { ignores: ["dist", "node_modules", "test-results", "playwright-report"] },
  ...ts.configs.recommended,
  ...svelte.configs.recommended,
  {
    files: ["**/*.svelte", "**/*.svelte.ts"],
    languageOptions: { parserOptions: { parser: ts.parser, svelteConfig } },
  },
  {
    rules: {
      "no-console": "error",
      eqeqeq: "error",
      "@typescript-eslint/no-unused-vars": ["error", { argsIgnorePattern: "^_", varsIgnorePattern: "^_" }],
      // Maps here are replaced, not mutated once shared: `$state.raw` already covers them.
      "svelte/prefer-svelte-reactivity": "off",
      // Untrusted output goes through lib/markdown, never through {@html}.
      "svelte/no-at-html-tags": "error",
    },
  },
  { files: ["scripts/**", "demo/**"], rules: { "no-console": "off" } },
);
