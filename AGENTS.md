# AGENTS.md

WackChatter 4 is a native macOS roleplay and character-chat app built in Rust, drawn with [Rune](https://github.com/anomalyco/rune), and connected to models through [WackCore](https://github.com/Intelios/WackCore). It replaces WackChatter 3.3 (Bun + React, on `3.0-Legacy` and currently `main`) and preserves its visual design, UX, and SillyTavern compatibility unless the designer decides otherwise.

**Keep this file short:** it is sent with every agent turn. Put implementation details in module header comments and regression rules in tests beside the code; read a module's header comment before changing it.

## Roles & safety

- **Roles:** The user is the **designer** (owns product design, features, and UI — bring design questions to them with a recommendation rather than settling them yourself). The agent is the **developer** (owns architecture, code, tests, docs, and local commits/branches).
- **`todo.md`:** Owned by the designer. Read it for context; never edit it.
- **Git & neighbouring repos:** Commit verified work freely with clear commit messages. Ask before pushing, merging into `main`, or modifying sibling repositories (`WackCore`, `WackCode`, `TokenTrail`).
- **Public repo & real libraries:** Commit synthetic fixtures only (`data/` is gitignored). 4.0 **never writes to a 3.x library** — it copies one (`crates/library/src/backup.rs`, stamped with `wackchatter.json`) and works on the copy. Reading lines of the designer's chats is fine where a job needs it, but never dump whole chats, and commit nothing from them. Never open an unstamped 3.x folder or create a fallback library over `Library::Away`.
- **`data/my-slips/`:** Bits of the designer's chats, for whichever AI does [BRIEF.md](tools/spelling/BRIEF.md). It stays out of the repo. The speller itself comes first and the designer's library second: once the AI is done, work through what `slips -- try` lists in `for-everybody.tsv` until nothing is left (end of the brief).
- **Real-LLM tests:** Use only the **"For Agents to Use"** connection (never rename/delete it or read keys out of `secrets.json`). Ask first, with estimated cost, before running paid OpenRouter/Claude caching checks.

## Workspace map

- **`crates/story`** (`wackchatter-story`): Pure domain logic — cards, presets, macros, lorebooks, regex scripts, token counting, Arena scoring, and prompt assembly. No disk, network, or UI.
- **`crates/library`** (`wackchatter-library`): Disk storage — `chats.db` (SQLite), character PNGs, presets, personas, `settings.json`, `secrets.json`, Co-Creator sessions, backups, and 3.x library copying/sync (`renew`).
- **`crates/engine`** (`wackchatter-engine`): Single-ordered background service loop (`Command` in → immutable `View` snapshot out) plus async model streams and worker pools. Depends only on `rune-image` for off-thread image decoding, so everything is testable without a window.
- **`crates/spell`** (`wackspell`): The spell checker. It has nothing of WackChatter in it, so it can be used anywhere. What it learned from public texts is packed into `words/en.words`, and what is right for one library comes from `engine::vocabulary`.
- **`crates/app`** (`wackchatter`): Rune UI window. Never blocks on disk, network, regex compilation, or heavy text layout.

| Touching… | Read first |
| --- | --- |
| Usage v2 ledger, library discovery, `wackchatter://` & `tokentrail://` links | [docs/tokentrail-integration.md](docs/tokentrail-integration.md) |
| Intentional prompt & request differences from 3.3 | [tests.rs](crates/story/src/prompt/build/tests.rs), [requests.rs](crates/engine/tests/requests.rs) |
| Co-Creator system prompts & tool contracts | `crates/engine/src/cocreator/*.md` |
| App logo & `.icns` build pipeline | [design/logo/README.md](design/logo/README.md) |
| What the speller learned from, and how to build `en.words` again | header of [run.ts](tools/spelling/run.ts), [words/README.md](crates/spell/words/README.md) |
| How it learns one person's slips | [slips.rs](crates/engine/examples/slips.rs), [BRIEF.md](tools/spelling/BRIEF.md) |

## Commands

Set `WACKCHATTER_LIBRARY=<dir>` to point runs or benchmarks at an isolated library (also suppresses usage ledger writes to `~/.wackchatter/usage/v2/`).

| Command | Purpose |
| --- | --- |
| `cargo run -p wackchatter` | Run the app against the 4.0 library copy |
| `cargo test --workspace` | Run the offline test suite (3.3 golden answers are checked in) |
| `cargo clippy --workspace --all-targets -- -D warnings` | Lint workspace (matches CI) |
| `cargo fmt` | Format workspace |
| `cargo run -p wackchatter -- --snap out.png --scene chat --size 1680x1050 --settle` | Render a headless UI scene to PNG (`--list-scenes` lists scenes; debug builds only) |
| `cargo test --profile quick -p wackchatter <bench> -- --ignored --nocapture` | Run frame-time benchmarks (`scroll_cost`, `home_cost`, `session_cost`, `arena_cost`, `spell_cost`) |
| `cargo run --release -p wackspell --example score` | Spelling scoreboard on public typos, after `bun tools/spelling/run.ts` (`osascript -l JavaScript tools/spelling/mac.js` is the Mac's own checker on the same ones). Run it after every change to `crates/spell` |
| `RUNE_FRAME_LOG=frames.jsonl cargo run --profile quick -p wackchatter --features frame-log` | Log live window frame timings |
| `cargo run -p wackchatter-library --example sample -- <dir>` | Build a synthetic library (`--endless`, `--village`, `--arena`) |
| `rune bundle -p wackchatter --format app --sign-identity -` | Package `target/bundle/WackChatter.app` (needed for macOS URL scheme routing) |
| `bun tools/answers/run.ts ../WackChatter-3` | Regenerate 3.3 golden test fixtures from a temporary `3.0-Legacy` worktree |
| `bun tools/compare/run.ts <library-copy> ../WackChatter-3` | Verify 4.0 and 3.3 build matching prompts across a library copy (prints counts only) |

To inspect 3.3 or run `tools/{answers,compare}`, check out a temporary worktree (`git worktree add ../WackChatter-3 3.0-Legacy && cd ../WackChatter-3 && bun install`) and remove it when done.

## Repo quirks & invariants

- **Pinned external dependencies:**
  - **WackCore** is pinned to one Git `rev`. To change both at once, build with `--config 'patch."https://github.com/Intelios/WackCore".wackcore.path="../WackCore/crates/wackcore"'` and don't commit the `Cargo.lock` that makes; then push WackCore and bump the `rev`.
  - **Rune** (`rune`, `rune-image`, `rune-kit`) is pre-release and pinned to one shared `rev` paired with `rust-toolchain.toml` (`1.99.1`). Bump them together deliberately, then test a real macOS window (occlude, minimise, hide, and restore — headless snapshots miss compositor bugs). Ask before filing upstream Rune issues; isolate any Rune workaround in one file with an explanatory comment.
- **No artificial model limits:** Never cap reply length, thinking tokens, summaries, or Co-Creator steps. Preset `openai_max_tokens` and `openai_max_context` are preserved on disk for SillyTavern round-tripping only; context budgets come from WackCore's model catalogue, and `max_tokens` is sent only when a provider wire format requires a ceiling.
- **Preserve unknown JSON keys & format quirks:** `serde_json` uses `preserve_order`. Always merge edits onto parsed originals so unknown keys survive across cards (read `ccv3` before `chara`, write both PNG chunks, keep top-level V1 and `data.*` mirrored), presets (4-space JSON, no trailing newline, live order `character_id: 100001`, all 12 built-ins, strip our `role: "documentation"` prompts before assembly), lorebooks (standalone uid map vs card `entries` array; `extensions` spellings like `useProbability` and `selectiveLogic` are load-bearing), and chat metadata (keep legacy `nexus` fields untouched even though 4.0 only runs `classic` summary or `off`). Write format tests before changing format code.
- **JS & SillyTavern parity (do not "fix"):** Use `story::js` and `regress` wherever ST or 3.3 relies on JavaScript string/number/regex behaviour. Replicated ST quirks are test-pinned on purpose: multi-word lore keys skip whole-word matching (`red dragon` matches inside `bored dragonfly`), `\W` without `u` treats non-Latin letters as word boundaries, `use_regex` is ignored in favour of `/…/flags` keys, and bare regex script patterns get no flags (`foo` replaces once; `/foo/g` replaces all).
- **Prompt caching & history packing:** Keep changing content at the end of the request. When history overflows the model's context, trim oldest messages forward to stable ~10% boundaries so the prefix stays cached across turns. On Claude/OpenRouter, mark fixed-prompt and pre-injection cache breakpoints — never mark prompt-end on every chat turn (Author's Note and post-history move every turn). Co-Creator transcripts are strictly append-only so earlier turns and thinking blocks never invalidate cache or get rejected by Claude. When debugging Claude cache misses on OpenRouter, inspect OpenRouter's rewritten upstream payload (see `WackCore/AGENTS.md`).
- **Identity & derived message state:** Characters key on bare PNG filename, personas on opaque filename stem, and presets/lorebooks on filename. In `chats.db`, `mes` is derived from `swipes[swipe_id]` (never stored independently), and legacy 2.x group rows (`kind != 'direct'`) stay untouched on disk and hidden. In cloud-synced folders (iCloud, etc.), `chats.db` disables SQLite WAL so `.db` and `-wal` cannot sync out of step.
- **Engine/UI synchronisation:** Text inputs only adopt engine snapshots once `App::heard` catches up to `App::order`, preventing stale snapshots from overwriting active typing.
- **Rune performance & layout traps:**
  - Long messages split into ~1,000-char rows (`engine::pieces`) pre-measured off-thread by the exact drawing code (`chat/plan.rs`), with nothing trailing the rows inside the scroll column. Re-run `scroll_cost` after transcript drawing changes (p99 ≤ 8.3 ms, max ≤ 16.7 ms).
  - Full-window layers/shaders cost 2–3 ms/frame on M1 and >1,024 changed primitives trigger a full-window redraw: batch dense primitives into a single `Shape`, bake fades into off-thread portrait cuts instead of per-row masks, and drive continuous animations via `Live`/`LiveShape`/`LiveText` in `App::poll` gated by `tx.window_visible()`.
  - On macOS, overlays above the transcript must precede it in the element tree with a higher `paint_order` (pointer hit-testing walks tree order and clips to parent bounds). Row children do not shrink or wrap text without `.shrink()`. Never combine Rune's automatic layout transitions with manual slide offsets (use `instant_changes()` or `Margin::lands`), and give conditional siblings stable keys.
