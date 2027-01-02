# Review line navigation — initial Linux GPUI smoke

Actual first integrated debug binary SHA-256 `e2cfe39669303e2ac8730b7aea8d9d1e518250288f8b99e486382310d8dfe8b6` (08:51 build). Isolated Xvfb 1440×1000, synthetic project in a genuinely ordinary /dev/shm directory, fresh HOME/XDG/OMP_STUDIO_HOME, missing Runtime, no model call or credentials. A lightweight harness ran the production Snapshot::capture/finish engine with synthetic text changes at 5 and 40; the conversation contains only two explicitly synthetic seeded messages. No recovery/save actions were invoked.

- [Split difference](review-navigation-smoke/initial/04-split-diff.png): blue line 40 is in the distinct second hunk.
- [Initial positioning](review-navigation-smoke/initial/08-split-exact-caret.png): clicking it reported exact line 40, but the editor viewport after banner layout initially ended at line 37. This is the visual issue addressed in the subsequent post-layout reveal fix.
- [Exact caret evidence](review-navigation-smoke/initial/10-split-selected-line40-visible.png): Shift+End from the untouched caret selected the full changed line 40; only the viewport was then scrolled to inspect it.
- [Unified diff](review-navigation-smoke/initial/11-unified-diff.png) and [exact unified caret evidence](review-navigation-smoke/initial/12-unified-selected-line40.png): same line 40 verified with keyboard selection.
- [Dirty draft refusal](review-navigation-smoke/initial/16-dirty-jump-blocked.png): edited the selected line in memory to USER_DIRTY_DRAFT_ONLY; attempted another historical line; the review refused.
- [Ordinary open preserves draft](review-navigation-smoke/initial/17-draft-preserved-after-refusal.png): ordinary open-current-file still opened the unchanged unsaved buffer; its caret remained on line 40.

Final post-layout reveal and separate external-stale/byte-proof tests pending.
