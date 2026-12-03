# My Simple AI

Before changing any screen or module settings, read [Interface](docs/specs/interface.md) and [Modular base](docs/specs/modular-base.md). Reuse shared controls and tokens, and verify both themes and the minimum window width. Keep notebook independent of optional modules. Do not delete user storage with code. Use small tested changes; run the repository's existing checks.

Keep the repository shallow: application files live directly in apps/, without a desktop wrapper. Tests live in tests/. The catalogue and independently built plugin packages live in plugins/, with one folder per plugin. Work-in-progress code from the old application stays archived until ported. Add subfolders only for an actual boundary (such as native code or tests). Never use build output as the home of source or examples.
