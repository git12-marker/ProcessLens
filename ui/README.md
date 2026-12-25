# ui

## Overview
Svelte 5 + TypeScript + Vite frontend package (`processlens-ui`, v`0.1.2`). Provides the Process Explorer, interactive HTML+SVG Process Graph, accessible Outline view, `Why?` evidence panel, settings/shortcuts modals, and glossary drawer, running against Tauri 2 IPC inside the desktop shell or in-memory mock data in a standalone browser.

## Interface
- `[package.json:name]` Private ESM package `processlens-ui` v`0.1.2` (`private: true`, `type: "module"`).
- `[package.json:scripts]` `dev` (`vite`), `build` (`vite build`), `preview` (`vite preview`), `check` (`svelte-check --tsconfig ./tsconfig.json`), `test` (`vitest run`).
- `[package.json:dependencies]` `@tauri-apps/api` `2.13.0`, `cytoscape` `3.35.1` (unused in `ui/src`), `svelte` `5.63.0`.
- `[package.json:devDependencies]` `@sveltejs/vite-plugin-svelte` `7.4.0`, `@tauri-apps/cli` `2.13.1`, `svelte-check` `4.8.2`, `typescript` `5.9.3`, `vite` `8.4.5`, `vitest` `5.1.2`.
- `[vite.config.ts]` `svelte()` plugin with `clearScreen: false`; dev server on `127.0.0.1:1420` (`strictPort: true`); build output to `dist/` (`emptyOutDir: true`, `target: 'esnext'`).
- `[svelte.config.js]` Configures `preprocess: vitePreprocess()`.
- `[tsconfig.json]` TypeScript `ESNext` bundler config (`strict: true`, `isolatedModules: true`, `noEmit: true`, `resolveJsonModule: true`, `types: ["vite/client"]`) covering `src/**/*.ts`, `src/**/*.js`, and `src/**/*.svelte`.
- `[index.html]` Entry document (`lang="en"`, `data-theme="dark"`) defining `<div id="app"></div>` and loading `/src/main.ts`.
- `src`: [./src/README.md](./src/README.md) - `main.ts`, `App.svelte`, 14 Svelte components (`./src/components/README.md`), and shared types/IPC/mock/layout/stores (`./src/lib/README.md`).

## Invariants
- `[package.json:private]` Marked `private: true` and `type: "module"`.
- `[vite.config.ts:server.strictPort]` Binds dev server strictly to `127.0.0.1:1420` rather than choosing an alternate port.
- `[vite.config.ts:build.emptyOutDir]` Clears `dist/` before each production build.
- `[tsconfig.json:compilerOptions.strict]` Enforces `strict: true`, `isolatedModules: true`, and `noEmit: true`.
- `[index.html:data-theme]` Initializes document theme attribute to `data-theme="dark"`.

## Side Effects
- `[vite.config.ts:server]` Running `vite` binds a TCP listener on `127.0.0.1:1420`.
- `[vite.config.ts:build.emptyOutDir]` Running `vite build` deletes existing files in `dist/` before emitting artifacts.
- `[index.html:script]` Loading `index.html` fetches and executes `/src/main.ts` as an ES module.

## Verification
- Run: `npm run check && npm test && npm run build` (in `ui/`)
