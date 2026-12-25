# ui/src

## Overview
Frontend application source root containing the Svelte 5 mount entry point, root view router and global keyboard coordinator, UI components, and shared TypeScript library/stores.

## Interface
- `[main.ts:mount]` Entry point (no exports) importing `./styles/tokens.css`, `./styles/app.css`, and `App.svelte`, mounting `App` onto `#app`.
- `[App.svelte:App]` Root component (no props/exports) coordinating `activeView` (`'explorer' | 'roadmap'`), modal/drawer flags (`settingsOpen`, `glossaryOpen`, `shortcutsOpen`), component refs (`explorerRef`, `roadmapRef`), polite `.sr-only` live region (`selectionStore.announcement`), and global keyboard shortcuts (`Escape`, `Ctrl/Cmd+F`, `Ctrl/Cmd+R`, `Ctrl/Cmd+Enter`, `Alt+ArrowLeft`, `/`, `?`, `w`/`W`, `Backspace`).
- `components`: [./components/README.md](./components/README.md) - `TopBar`, `StatusBar`, `ExplorerView`, `ExplorerDetails`, `ProcessTable`, `ProcessGraphView`, `ProcessGraphCanvas`, `ProcessGraphInspector`, `ProcessGraphOutline`, `WhyPanel`, `SettingsModal`, `GlossaryDrawer`, `ShortcutsModal`, `Icon`.
- `lib`: [./lib/README.md](./lib/README.md) - Domain types, formatters, glossary, Tauri IPC wrappers with browser mock fallback, graph layout/highlight engine, and singleton Svelte 5 stores.

## Invariants
- `[main.ts:target]` Throws `Error('Root element #app not found')` if `#app` is absent.
- `[App.svelte:onMount]` Awaits `settingsStore.init()` before `processStore.init(...)` so initial polling honors saved preferences. Auto-selects an initial process only when `!selectionStore.selectedId && processStore.byId.size > 0`, preferring the first display row with `access === 'accessible' && key.pid > 4`, falling back to `displayProcesses[0]`.
- `[App.svelte:onMount]` Forwards live ticks to `roadmapStore.applyTick(tick)` only while `activeView === 'roadmap'`.
- `[App.svelte:handleGlobalKeyDown]` Processes `Escape` in strict priority order: `whyTarget > settingsOpen > glossaryOpen > shortcutsOpen > selectedNodeId !== null > activeView === 'roadmap'`. Blocks unmodified shortcuts (`/`, `?`, `w`/`W`, `Backspace`) while focus is inside an editable element (`INPUT`, `TEXTAREA`, `SELECT`, `isContentEditable`).
- `[App.svelte:handleRevealMatch]` Opens the `'children'` inspector tab for `overflow:` IDs instead of calling `expandHub`, and always clears `roadmapStore.searchQuery`.
- `[App.svelte:ProcessGraphView.onVerifySignature]` Selects the target process in `selectionStore` (when found) before calling `checkSignature()`.

## Side Effects
- `[main.ts:styles]` / `[main.ts:mount]` Imports global CSS and mounts `App` into DOM `#app`.
- `[App.svelte:onMount]` Initializes `settingsStore` and `processStore`, attaches tick listener (updating `selectionStore` and `roadmapStore`), and tears down tick listener, `processStore`, and `settingsStore` on unmount.
- `[App.svelte:svelte:window]` Registers global `window` `keydown` handler and dispatches mutations across all four singleton stores.

## Verification
- Run: `npm run check` and `npm test` (in `ui/`)
