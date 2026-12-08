import js from '@eslint/js';
import svelte from 'eslint-plugin-svelte';
import tseslint from 'typescript-eslint';
import globals from 'globals';

export default tseslint.config(
  { ignores: ['dist/', 'node_modules/', 'src/lib/bindings/'] },
  js.configs.recommended,
  ...tseslint.configs.recommended,
  ...svelte.configs['flat/recommended'],
  {
    // Parse `<script lang="ts">` blocks in .svelte files with TypeScript.
    files: ['**/*.svelte', '**/*.svelte.ts'],
    languageOptions: {
      parserOptions: {
        parser: tseslint.parser,
      },
    },
  },
  {
    // The UI runs in the webview: browser globals (setInterval, document, …).
    languageOptions: { globals: globals.browser },
  },
  {
    rules: {
      // CLAUDE.md "Security": never use {@html} with site data. Svelte escapes
      // by default; {@html} needs an explicit, reviewed exception.
      'svelte/no-at-html-tags': 'error',
    },
  },
);
