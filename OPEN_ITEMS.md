# Open items

A ranked tracker, so work survives between sessions. Each entry says what is still
true, where it is, and what fixing it would take — checked against the source, not
remembered.

Line numbers below were verified on 2026-12-04 against the working tree. They drift;
the function and file names do not. Re-check before trusting a line number.

Detailed reasoning for several of these is in `PERFORMANCE_REVIEW.md`, which was
written as a tab-switching review and covers the same ground from a different angle.
Where the two disagree, the source wins.

---

## Ranked, most valuable first

### 1. ~~macOS fails 15 tests in CI, and 14 of them are deterministic~~ — CLOSED

**Closed 2026-12-07.** macOS is green. Evidence, both after the Find-in-Files chord
fix landed:

- Run `47598202004` on `25aa6f6` (*"fix: bind the Find in Files chord in the global
  and Input contexts"*, 2026-12-06) — `build (linux)`, `build (windows)`,
  `build (macos)` all success.
- Run `47903910389` on `eef0468` (2026-12-07) — all three success. The macOS `Test`
  step reports `test result: ok. 195 passed; 0 failed; 0 ignored`.

So the re-run this item was waiting for happened, and it passed. **The "next pass"
investigation described below is no longer needed** — no one should spend time
establishing where the cursor lands after `type_text`, because the tests now pass.

Worth recording as a correction to the reasoning below: this item argued the
`secondary-` conversion "was never going to fix these," because the failures looked
like cursor placement rather than key mapping. macOS is now fully green, and the theory
lost — but not for the reason the note above guessed.

The real cause was **missing `cmd-shift-*` bindings for home and end** on macOS. Those
chords were never included in the initial macOS keybinding work. Once the failing
tests were identified it was clear that **cursor placement** was the symptom, not the
cause: the keybindings that set cursor placement weren't taking effect. Specifying the
correct mapping fixed the build.

Separately, there was **work on where the keybindings live**, so that **gpui-kit
wouldn't override them**. That's a distinct problem from the mapping gap, and it's
easy to conflate the two — the fix was correct mappings in the right place, not a
different chord table.

Keep the analysis below anyway; the negative result is still useful if a
cursor-placement regression ever reappears. If home/end-via-shift chords are added to
any other platform, check both halves: that the chord is mapped, and that nothing
higher in the dispatch order swallows it.

<details>
<summary>Original analysis (kept for the negative result)</summary>

Linux and Windows were green at the same commits. Only macOS was red: 179 pass, 15 fail.

Ranked first because it was the only open item with a failing test suite attached, and
because the obvious theory — that the `ctrl-` spelling was wrong on macOS — turned out
to be mostly irrelevant.

**Update 2026-12-05.** The `cmd-home`, `cmd-end`, `cmd-shift-home` and
`cmd-shift-end` chords are now bound in `src/workspace/mod.rs` `init` (context
`"Input"`), mirroring the `ctrl-` variants that gpui-base installs only off macOS.
The macOS CI run at `c6ad615` went from 15 failures to 3: the 12 cursor-placement
failures listed below now pass.

**Update 2026-12-05 (later).**
- The two minimap failures (`0` vs `301` lines) were a test-settle timing bug,
  fixed by 4f559d2 (`test: poll for the minimap build instead of a fixed settle`).
- The last one, `find_in_files_opens_the_match_at_its_line`
  (`assertion failed: dialog_open(cx, handle)`), was **not** timing. The chord
  `secondary-shift-f` resolves to `cmd-shift-f` on macOS, and gpui-base's built-in
  `cmd-shift-f` -> `Replace` (registered in the `"Input"` context) outranked
  inkstone's `"Workspace"`-context `FindInFiles` binding, so the action never ran.
  Fixed by binding the chord in the global (no-context) and `"Input"` contexts
  in `src/workspace/find_in_files.rs` `init`, so it outranks gpui-base's
  `Replace` binding; the test presses stay on `secondary-shift-f`
  (`src/workspace/navigation_tests.rs` lines 58 and 77).

**What the three runs said.** Across `29e75fe`, `2f00531` and `b954f96` the failing set
has been 18, 16, 15. Four tests were fixed by binding chords as `secondary-`
(`applying_a_color_keeps_the_format_and_undoes_in_one_step`, `ctrl_g_jumps_to_a_line`,
`saving_trims_line_ends_and_undo_brings_them_back`,
`sort_lines_runs_on_the_whole_file_as_one_undo_step`), two others broke and later
recovered, and **the remaining 14 had byte-identical assertion values in all three
runs**. Identical values across runs means deterministic, not flaky.

**They were a cursor-placement bug, not a key-mapping bug.** Every one of the 14 shared
a single signature: the cursor or selection lands somewhere the test did not expect,
usually at the document end instead of the start.

- `find_tests` (all three) reported `"3 of 3"` where `"1 of 3"` is expected — the
  cursor was on the last match, i.e. still at the end, so the `secondary-home` in the
  `workspace_with` helper did not move it
- `colors_are_found_on_open_and_follow_typing` returned the two colors in reverse
  order — text typed after `secondary-end` landed at the document *start*
- `line_shortcuts_duplicate_move_and_undo` duplicated the last line (`"a\nb\nc\nc"`)
  where the first was expected (`"a\na\nb\nc"`)
- `disk_tests` and `session_tests` showed typed text joined the other way round

**Control-modified keys do reach the keymap on macOS.** `navigation_tests` and
`palette_tests` press `ctrl-w`, `ctrl-p`, `ctrl-shift-f`, `ctrl-shift-t` and were
fully green before the conversion. So "macOS drops Control chords" was wrong, and the
`secondary-` work — which is correct on its own merits and gives Mac users `Cmd+F`,
`Cmd+S` — was never going to fix these.

**The one genuinely new failure.** `navigation_tests::find_in_files_opens_the_match_at_
its_line` failed on `assertion failed: dialog_open(cx, handle)` in the runs since
the conversion. It was the chord collision described above, not a timing issue: the
dialog assert runs before any clock advance, and the search debounce comes later in
the test.


**Next pass.** Establish where the cursor actually is after `type_text` into a fresh
tab on macOS, and which of the first mover keys is being dropped. `find_tests` is the
smallest reproduction: its helper types, presses `secondary-home`, then opens Find, and
the very first assertion distinguishes the two.

</details>

### 2. Clippy: 3 warnings, all pre-existing — fixed

`cargo clippy --all-targets` reported exactly three. None were introduced by
the swatch-default, aria-label, or debounce work:

| Where | Warning | Fix |
| --- | --- | --- |
| `src/single_instance.rs:60` | needless borrow (a Unix-only view) | the borrow is required on Windows, where `path_bytes` returns `Vec<u8>`; `path_bytes` now returns `Vec<u8>` on every platform, so `&path_bytes(path)` is correct everywhere and clippy stays quiet on Linux |
| `src/tab_color.rs:41` | very complex type | the `THEME_CYCLE` cache tuple is now a `ThemeCycle` struct |
| `src/workspace/buffer.rs:107` | too many arguments (8/7) — `Buffer::new` | `Buffer::new` now takes `(id, BufferParams, window, cx)`; `BufferParams` groups document, text, indent width, show-whitespace, and word-wrap |

The `BufferParams` struct was
introduced at the one construction site (`push_buffer`); there were no other call
sites to touch.

The fourth, `main.rs` "items after a test module", is gone — moving the test module
to the end of the file fixed it.

### 3. The `RenderKey` whitelist is untested

`RenderKey` (`src/workspace/buffer.rs:25`) lists five fields — cursor, selection,
text length, scroll, visible row range. The observer compares it to decide whether a
cursor-blink notify should repaint the window.

It is a whitelist by construction: anything not in the key is invisible to the
repaint decision. That is the point, and also the risk. If a future change makes the
status bar or minimap depend on something outside the key, tabs stop redrawing and
nothing fails loudly. There is no test asserting that a blink-only notify skips the
repaint, so a regression would be silent.

**Fix.** A test that counts `cx.notify()`-driven repaints across a blink and asserts
the count does not move. Then adding a field to `RenderKey` becomes a deliberate,
covered act.

### 4. The syntax highlighter is dropped when a refresh is cancelled

`cancel_minimap_refresh` (`src/workspace/minimap.rs:96`) clears
`buffer.minimap.refresh` and nothing else. The highlighter built for the cancelled
pass goes with it, so the next refresh rebuilds it via `SyntaxHighlighter::new`.

Correct, just wasteful: cancel-and-restart cycles (typing through a burst) throw away
a built highlighter each time. Low impact — the rebuild is not on the per-frame path
— but it is the kind of thing that gets re-discovered and re-litigated.

**Fix.** Keep the last built highlighter on the buffer and reuse it when the language
hasn't changed.

### 5. `layout_swatches` is O(V²) per paint — deliberately not fixed

Kept here so it does not get re-ranked from the top of the list by someone reading
the old notes. It was ranked first in an earlier review and that was wrong.

`layout_swatches` (`src/workspace/color_swatches.rs`) calls `range_to_bounds` twice
per visible color line, and `range_to_bounds` scans `last_layout.lines` linearly per
call. So the naive reading is O(V²).

Three things make it a non-issue:

1. **V is the viewport row count**, roughly 30–60, and the loop breaks at
   `line.start > viewport_end`. A few thousand pointer-chases per paint, against an
   editor that is already doing full layout and paint.
2. **It is gated on content.** `render_with_swatches` returns early when
   `buffer.colors.is_empty()`, so files with no color values never call it at all.
3. **It is gated on the setting,** which now defaults off.

**The constraint that blocks a real fix.** `LastLayout` and its
`visible_line_byte_offsets` are `pub(super)` inside gpui-base, and
`line_and_position_for_offset` is not public. `range_to_bounds` is the *only*
public offset→pixels accessor on `EditorState`. There is no public way to reach the
layout rows, so a binary search from InkStone is not possible — it would need a
gpui-base change or an upstream API.

Recording a `line` index on `ColorLine` during `scan()` would not fix it either: the
index gives you the row, but the swatch x still needs glyph-level layout, which is
what `range_to_bounds` is for. Don't bother without the upstream change.

---

### 6. `env_dir` warned "never used" on macOS — gated by platform

`src/storage.rs` defined `env_dir` unconditionally, but it is only referenced in
the Linux XDG branch of `Storage::from_env` and the `storage_uses_xdg` test, both
excluded on Windows and macOS; the macOS branch/test use `home_dir`. So on macOS the
function compiled-but-never-called and the compiler emitted `function env_dir is
never used`. The warning appeared only on macOS (CI run 47566069233); Linux and
Windows already called `env_dir`, so they were clean.

**Fix.** Gated the definition with `#[cfg(not(target_os = "macos"))]` so `env_dir`
is only defined where it is actually called (Windows and Linux). Verified with
`cargo check`, `cargo clippy --all-targets`, and the storage unit tests.

## The debounce question is settled: per-mirror, not shared

The shared-mirror idea — one debounced task doing colors, preview, and minimap
together — was tried three times and never landed. It was also the wrong shape:

- A single task would re-run *all* mirrors after every debounce, including the color
  scan even when swatches are off.
- The mirrors have different natural triggers.
- Per-mirror debounce (what `recount_words` already does) is simpler and local.

Per-mirror won, and `sync_preview` now follows it with `PREVIEW_SYNC_DELAY`. Don't
re-open this without a reason.

### The trap that comes with any new debounce

A debounce moves work off the keystroke and onto a timer, and tests that type-then-
assert immediately stop seeing the update. Two preview tests broke this way and were
fixed with a `settle` helper (`advance_clock(400 ms)` then `run_until_parked`),
matching `minimap_tests`. Any new debounced path needs the same treatment in the
tests that exercise it.

---

## Done, for the record

So these do not get re-investigated:

- **`render_tab` allocated a `String` per tab per frame.** Fixed: `Buffer` now caches
  the accessibility label in a `RefCell` keyed on the dirty flag, and `render_tab`
  reads it. Lazy at read time rather than synced at every dirty transition, because
  the dirty flag flips from six files and a missed hook would show up as a stale
  "unsaved" label.
- **Color swatches defaulted to on.** Now off by default (`src/storage.rs`). The
  scan it schedules ran on every text change whether or not the file had color
  values, so non-web files paid for it and never saw a swatch. `swatches_start_off_
  and_the_toggle_catches_up` pins the new default and that toggling reaches text
  that was already open. See `MAINTAINER_NOTES.md` for what the flip does to
  existing saved configs.
- **`layout_swatches` scanning from the document start.** Already bounded by a
  `partition_point` before the perf work; see item 4 above for what remains.
- **`sync_preview` had no debounce.** Fixed: `PREVIEW_SYNC_DELAY`, 200 ms, in
  `src/workspace/mod.rs`. Follows the `recount_words` pattern rather than a shared
  mirror task.
- **`SessionWriter` used an unbounded channel.** Fixed: `mpsc::channel(1)` with
  `try_send`, and the worker drains to the newest snapshot before writing. Note
  `try_recv` yields the item directly where `try_next` yielded an `Option` — the
  shapes are not interchangeable.
- **`refresh_labels` was missing on the pristine-tab reuse path.** Fixed in
  `src/workspace/files.rs`; a tab that started as "Untitled" and was later given a
  file kept the stale label. `opening_a_file_into_pristine_untitled_renames_tab`
  covers it.
- **Test temp directories were keyed on the test's name.** Fixed: `temp_dir` /
  `test_dir` now append an atomic counter, so no two calls can share a directory
  whatever name they pass. Applied to all three copies (`src/storage.rs`,
  `src/workspace/tests.rs`, `src/theme/mod.rs`) — the other two had unique names only
  by luck. This was the intermittent Linux CI failure, where two storage tests both
  passed `"partial"` and each call's `remove_dir_all` wiped the other's files between
  the write and the read.

  **The trap, for any new path that reads files a test wrote.** `load_json`
  (`src/storage.rs`) falls back to `T::default()` on anything it cannot parse. A test
  that races therefore does not error, it silently gets the struct default and asserts
  against that. Look for a value that equals `Settings::default()` before looking for
  anything exotic.
- **Chords were spelled `ctrl-` everywhere.** Fixed: `secondary-`, which gpui resolves
  to `Cmd` on macOS and `Ctrl` elsewhere. `Ctrl+Tab` and `Ctrl+Shift+Tab` stay on
  `Ctrl` deliberately — macOS gives `Cmd+Tab` to the window manager. This is item 1's
  premise and it did not hold: the conversion moved the macOS count from 18 to 15 and
  changed *which* tests failed, without touching the deterministic core.

---

*Verified by CI run `47903910389` (2026-12-07, commit `eef0468`), not by a local run:
Linux 195 passed, macOS 195 passed, Windows 186 passed — 0 failed and 0 ignored on all
three. Item 1's pending macOS re-run is done and green.*

**How the test count is measured, because counting it by grep is a trap.** The suite
uses two different test attributes:

| Attribute | Count |
| --- | --- |
| `#[test]` | 120 |
| `#[gpui_kit::test]` | 79 |
| **total test functions** | **199** |

`grep -c '#\[test\]' src/` returns 120 and looks like the whole suite. It is not —
`#[gpui_kit::test]` wraps gpui's `TestAppContext` and accounts for the other 79. Anyone
re-deriving this number should count both attributes, or just read the `test result:`
line out of a CI log, which is what the numbers above come from.

The 199-to-195 gap is platform gating (a few tests are `#[cfg(unix)]` or
`#[cfg(target_os = ...)]`), and Windows runs 186 for the same reason. Neither number
is a bug; do not "fix" the difference.

Re-run `cargo test` and `cargo clippy --all-targets` before acting on the line
numbers here — they were verified on 2026-12-04 and drift.
