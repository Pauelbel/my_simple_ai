# My Simple AI

Before changing any screen or module settings, read [Interface](docs/specs/interface.md) and [Modular base](docs/specs/modular-base.md). Reuse shared controls and tokens, and verify both themes and the minimum window width. Keep notebook independent of optional modules. Do not delete user storage with code. Use small tested changes; run the repository's existing checks.

Keep the repository shallow: the notebook UI lives in src/, the native shell in src-tauri/, the public plugin catalogue in modules/catalog.json, and runnable examples directly in examples/. Keep unreleased plugin implementations outside this checkout. Add subfolders only for an actual boundary (such as native code or tests). Never use build output as the home of source or examples.
