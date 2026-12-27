# WackChatter 4

Roleplay and character chat as a native app: Rust, drawn with [Rune](https://github.com/anomalyco/rune), talking to models through [WackCore](https://github.com/Intelios/WackCore). It replaces 3.3, a Bun and React app, and has to look and behave the same unless the designer decides otherwise.

3.3 lives on `3.0-Legacy` (and `main`, for now). The tests don't need it: its answers are saved beside them. To read it, or to make those answers again, check it out for as long as that takes (`git worktree add ../WackChatter-3 3.0-Legacy`, then `bun install` in it). Change it only when asked for a 3.3 fix.

## Roles

- **The user is the designer.** They own the design, what's in the app, and its interface. Take every design question to them with a recommendation, and never settle one yourself.
- **The agent is the developer.** It owns the tech stack, architecture, code, docs, commits and branches, and can change or replace any of them without asking.
- **`todo.md` is the designer's.** Read it for context. Never edit it.
- Ask before pushing, merging into `main`, or changing WackCode or TokenTrail.

## Other people's data

- **This repository is public.** Only made-up chats and cards go in it. `data/` is a real library with real keys, and stays ignored.
- **4.0 never writes to a 3.x library.** It copies one (`crates/library/src/backup.rs`) and works on the copy. The designer's daily library is `~/wackchatter/data`: read it only to copy it, and never print what is in a chat.
- **Real-model tests** go through the **"For Agents to Use"** connection, never another one. Don't rename or delete it. The Claude caching checks need the OpenRouter key: ask first, with the likely cost.

## No limits

The designer's rule since 3.0: the app never holds a model back. It caps no reply, no thinking and no summary, stops no Co-Creator after so many steps, and shortens nothing a person wrote. Limits waste money and good work, and a model doesn't need the guard rail.

- A preset's own cap (`openai_max_tokens`) stays in its file for SillyTavern and is never sent, whatever `openai_max_tokens_unlimited` says. Nothing in the interface offers one.
- The only limits are the model's own. Where a format insists on a number, name the most the model can write.
- People stop a model. The app doesn't.

## Commands

| Command | Purpose |
| --- | --- |
| `cargo run -p wackchatter` | The app, on your own copy of the library. |
| `cargo test --workspace` | Everything. Nothing reaches the internet. |
| `cargo clippy --workspace --all-targets -- -D warnings` | Lints, as CI runs them. |
| `cargo fmt` | Formatting, which CI checks. Never with `--all`: that rewrites WackCore too, while it is read from its folder. |
| `bun tools/answers/run.ts ../WackChatter-3` | Asks 3.3's code for the answers the tests in `crates/story`, `crates/engine` and `crates/app` compare with. |
| `SEED=2 TIMES=20 ANSWERS=<folder> bun tools/answers/run.ts ../WackChatter-3`, then `ANSWERS=<folder> cargo test -p wackchatter-story --test answers` | Twenty times as many other questions, outside the repository. After changing anything those tests hold. Of the markdown ones, about 30 in 12,000 differ: scraps run together without a space. |
| `bun tools/compare/run.ts <a copy of a library> ../WackChatter-3` | Whether both versions would send the same for every chat of a real library. It prints counts, never words. After changing anything about a prompt. |
| `bun tools/words/run.ts <folder>` | Packs OpenAI's word lists for counting tokens. Only when they publish others. |
| `cargo test --release -p wackchatter scroll_cost -- --ignored --nocapture` | What scrolling costs, frame by frame. `--profile quick` builds sooner and measures nearly the same. |
| `RUNE_FRAME_LOG=frames.jsonl cargo run --profile quick -p wackchatter --features frame-log` | The real window, with what every frame of it took written to that file. |
| `cargo run -p wackchatter -- --snap chat.png --scene chat --size 1680x1050 --settle` | A picture of a made-up chat, without a window. `--list-scenes` names the others. A release build doesn't have these flags. |
| `cargo test --release -p wackchatter home_cost -- --ignored --nocapture` | The same for Home, with the pointer going along the line. |
| `cargo test --release -p wackchatter session_cost -- --ignored --nocapture` | The same for a long session with either Co-Creator, while it is written in too. |
| `cargo test --release -p wackchatter arena_cost -- --ignored --nocapture` | The same for the Arena after 1,500 rounds. |
| `cargo run -p wackchatter-library --example sample -- <folder>` | The made-up library, written to a folder. `--endless` adds the chat of 10,000 messages, `--village` enough people to fill Home, `--arena` rounds and tournaments. |
| `rune bundle -p wackchatter --format app --sign-identity -` | The app to double-click, in `target/bundle`. |
| `uv run --with fonttools,brotli,uharfbuzz,resvg-py,pillow design/logo/source/build.py` | Draws the logo again and packs the app's icon out of it. `design/logo/README.md` says what is what. |

`WACKCHATTER_LIBRARY` points the app and the benchmarks at another library.

## The crates

| Crate | Holds |
| --- | --- |
| `crates/story` | Cards, presets, macros, lore, regex, and how a chat becomes a request. No files, network or window. |
| `crates/library` | Everything on disk: chats, cards, personas, keys, backups. |
| `crates/engine` | The service behind the window: loading, saving, replies, the Co-Creator loop. Needs no window. |
| `crates/app` | The window. |

- **The window never waits.** A file, the network, a regex or a big layout happens on the engine's threads. The app sends a command and later gets a snapshot, which it draws as it is.
- The engine uses Rune's picture decoder and nothing else of it, so everything it does can be tested without a window.
- **WackCore is read from `../WackCore`, on its `chat` branch,** until that is on GitHub. Pin a revision in `Cargo.toml` then, before anything here is pushed: nobody else can build it as it is.
- **Rune is pre-release and pinned.** Move the revision on purpose, together with `rust-toolchain.toml`, and look at the real window afterwards: put another one over all of it, minimise it, hide it, and bring it back each time. One revision left it black for good on macOS 27, and no test can see that. Its API is listed in `docs/api-index.md` of its checkout. They take issues, not pull requests: ask the designer before posting one. A workaround for it goes in one file with a comment saying what it works around.

## The transcript

The whole chat is one list, and it has to stay as fast as it is. Run `scroll_cost` after changing how anything in it is drawn, on a copy of a real library too: 99 frames in 100 within 8.3 ms, none over 16.7.

- **A row is a piece of a message**, about 1,000 letters of it (`engine::pieces`). A row is laid out in the frame it scrolls into view, and a page of text takes longer than a frame has.
- **Heights are measured before anybody scrolls to them**, on other threads, by the same code that draws (`chat/plan.rs`). A height that depends on something the measuring doesn't know makes the scroll bar jump.
- `a_message_takes_the_room_it_did_in_3_x` holds every message to the height Chromium gave it.
- **Nothing may come after the rows in the scrolling column.** A reply that is being written is the last row itself. With anything behind them, the end of the chat is not where the list thinks it is.
- **A layer as large as the window costs an M1 two to three milliseconds a frame**, whatever is in it, because Rune draws everything on a Mac with one shader. The backdrop has a small one of its own (`backdrop/room.wgsl`). Think twice before adding another layer.
- **One background becomes another by and by** (`Scenes` in `backdrop/room.rs`), with its dim and what moves over it. The picture is made and kept where it isn't seen too, or somebody who goes home would wait for it.
- **Rain, snow and the rest have a shader of their own too** (`backdrop/weather.*`), behind the chat or in front of it. It asks for a picture only as often as what moves needs one, and for none while the window is out of sight or motion is reduced.

## The window

- **Only what changed is drawn again.** What moves by itself (the dots, the light under the composer, the island) is worked out frame by frame in `App::poll` and drawn in a `LiveShape`, `Live` or `LiveText`, without building the view. It asks for the next frame only while `tx.window_visible()`, by a timer with a name of its own (`timers` in `app.rs`).
- Rune draws the whole window once more than 1,024 pieces of it changed, or most of its area. A gradient in a `Shape` is one piece per pair of stops at an angle or out from a point, and thousands along a line. The backdrop says itself when it is as it was.
- **Every element costs something in every frame,** changed or not. Hundreds of small things belong in one `Shape`, as in Inspect's strip.
- **What changes because of a click or a key slides and fades by itself.** Where 3.3 changed at once, say `instant_changes()`. Whatever has neighbours that come and go needs a key, or it is taken for another one and laid out and faded in anew.
- **Either Rune slides something or we do, never both,** or it begins as far on the wrong side as it has to go. What `margin.rs` sets apart itself goes through `Margin::lands`.
- **The top of the window is its title bar** (`bar()` in `main.rs`), because nothing else moves it or fills the screen on a double click. Whatever is laid over the top needs one of its own, as the margin has.
- **Every page that isn't a chat has its ways out in words** at the ends of its top (`ways.rs`, and the Arena's own beside its tabs), on one line with the Mac's buttons. An icon in a wing wasn't found.
- It opens where and as large as it was left (`frame.rs`, `window.json` beside the library).
- Of two values given to a `Live` for the same frame, only the last counts. To set something apart and then let it slide back, it has to be drawn apart first (`margin.rs`).
- **What lies over the chat comes before it in the tree,** with a `paint_order` that puts it on top: macOS takes the first thing it finds under the pointer. It looks only inside of what holds a thing, so whatever holds buttons has to be as large as the room they take. Menus are laid out with what they hang from, so they stay last.
- Nothing in a row shrinks unless it says `shrink()`. Text that should wrap there needs it, and `wrap_anywhere()` where somebody can write a link.
- A list to choose from is `choice.rs`, wherever it hangs. It asks for what is in it when it opens.
- The keyboard gets to every button, as on a web page. One beside a field says `preserve_focus_on_press`, and the caret stays where it is.
- **Portraits are cut on other threads** (`Engine::pictures`, `Cut`) to the size they are seen at. The window draws what there is and is woken for more. The fade of a strip in the list is part of its picture, because a mask would be a layer for every row.
- A drag that carries something only begins from the element that was pressed itself. A button on a row that can be dragged has to carry it too.
- A field that says something else goes through `controls::refill`: a new `TextEdit` in its place would take the keyboard away from whoever is in it.
- A button that asks for another press goes through `controls::disarms`, and forgets about it once somebody goes elsewhere.
- **How large everything is** (`zoom.rs`) goes to Rune before the view asks for the window's size, and from then on every size is in those points. Only the Mac's own buttons stay as they are (`Stand::clear`). A narrow window is drawn smaller than somebody asked for rather than cut off.
- What has a key of its own is in the menu bar too (`menus.rs`), and a message's buttons are in the menu under a right click (`chat/menu.rs`). Something new belongs in both places.
- **A file let go anywhere goes where it belongs** (`drops.rs`). What it is, only its inside says (`library::Parcel`), and the engine looks. An element that takes files itself, as a persona's portrait does, wins over the window.
- A field for prose says `spellcheck(theme.spells)`, which is somebody's to turn off. One for names, patterns or code says nothing.
- A window in a test isn't in front until `window_focus(true)`, `frame` takes the length of a step, and what a test changes from outside goes through `window.update`. Tests can't see that something looks wrong: take a picture, and try the real window.

## Home (`home.rs`)

What there is while no chat is, and what the app opens on. The designer picked "The line-up" for it, and Welcome with it.

- **Whoever was talked to last stands in front**, then everybody else who was, then those nobody has met, the newest first. It is made of the chats and people the engine lists (`lineup::line`), and says of a character what goes on in any of their chats.
- **Only widths move.** A picture is cut once for an open strip and lies still behind it, so opening one never reads, scales or lays out a picture. Sizes are rounded up (`strip::STEP`), or dragging the window would cut every one of them again and again.
- **One shade over a picture, never two.** Every layer costs the graphics chip as much as the strip is large: a second shade and a ground under each picture took a third of the frame. Run `home_cost` after changing a strip.
- The gap before a strip belongs to it. Whoever goes along the line would point at nobody between any two otherwise, and all of them would close and open again.
- The page has the colours of whoever is in front (`App::host`). Pointing at somebody else changes only their own strip.
- The wings stay out wherever there is room beside the island. In a chat the first button is the way home, and ⇧⌘H is everywhere.
- What isn't built yet is there, dimmed, and says so. Take its `later` away in `home/foot.rs` once it is.
- The Co-Creators' buttons lead to their sessions. A session that is written in elsewhere stands in the island beside the chats (`island/others.rs`).
- **It never says that it is up to date** until something looks (step 11). The version stands at the bottom left, and what is said about updates goes beside it.
- **Welcome is there while `View::beginning` is.** The engine makes an empty library by itself where there is none, and `beginning` says that nobody is in it. While that is `None` and there is nobody either, they are still being read, and nothing is drawn.
- To look at Welcome, start the app with `HOME` set to an empty folder. With your own, it finds your 3.x library and counts what is in it.

## The service (`engine::service`)

- **One thing happens at a time, in the order it was asked for.** Only replies are written elsewhere, and what comes of them comes in through the same queue. Several chats can be written in at once, whether anybody looks or not.
- **A reply is no part of the chat until it has ended.** Until then it is `Open::live`, drawn as the last row. Stopping, quitting and changing the library end it with what there is of it.
- **A provider that fails before any of its reply came is asked again,** six times in about a minute. Once anything of it is there, a failure is told instead, because asking again would throw that away.
- A chat is written down as soon as something in it changed, only the messages that did, and only over the revision it was read at. If that fails, it says so and keeps everything until the next try.
- **The preset in use is worked on in memory** (`engine::bench`). What isn't saved counts for the next reply, waits in `unsaved.json` over a restart, and goes on top of whatever else was written to the file meanwhile.
- **A persona is worked on in memory too,** and written down a moment later. A name, a description or a colour counts from the first letter, in every open chat.
- **Lorebooks are worked on in memory too** (`engine::books`), and every chat draws on them as they stand there. If something else wrote to the file meanwhile, both changes end up in it, entry by entry and field by field (`Book::on_top_of`). A new name goes into every card, persona and setting that asked for the old one.
- **Fields follow the engine only once it has heard everything the window sent** (`App::order`, `App::heard`), or they would undo what somebody is typing.
- **A setting is changed with `Command::Set`,** whose place has a `/` in it for something inside a setting (`summary/auto`). Everything beside that stays.
- **A regex is compiled and run in the engine only,** the one somebody is typing included. The window hears whether it works and what came of it (`Rules`).
- **Words are looked for in the engine** (`engine::find`), in the whole chat as it is drawn. A `Hit` names a message by its place and revision, so one that is out of date marks nothing. The marks are only painted: a row never changes its height for them.
- **A summary is written in as many parts as its model needs,** and each is on the disk before the next one is paid for (`service/memory.rs`). It goes on when somebody leaves the chat. Nobody can ask for a reply there meanwhile.
- What somebody says for a line on Home is `story::quote`: the first thing said aloud, never what is done.
- What a model is asked that isn't a reply is an errand (`service/errands.rs`). It is stopped once nobody waits for it, and its tokens are written down like a reply's.
- Presets and lorebooks are known by the name of their file: `library::named`.
- Names are listed in a browser's order, accents included: `story::alphabet::Alphabetical`.
- **`library::backup::renew` makes the copy of a 3.x library again** and keeps what was done here since. Files are merged by themselves (`backup/merge.rs`): the copy notes each one's date, so a file that differs from it was changed here, one that is newer there was changed there, and where both are true both stay. What lives inside `chats.db`, the settings, the keys, `unsaved.json` and the bin is brought by its `keep`, and something new in one of those has to be added there.
- **Where the library is stands outside it** (`library::Whereabouts`, a note beside the usual folder; `WACKCHATTER_LIBRARY` wins over it). A move is whole in its new place before the note is written, and the old folder only goes after that. A library that isn't where the note says is `Library::Away`: never open or make another one in its stead.
- **A deleted chat is a file in the bin** until somebody throws it out. A backup is a zip whose folder can be opened as a library; it takes a copy of `chats.db` through SQLite, never the file itself.
- **A copy catches up when the app starts** (`begin_on`), whenever something was written in 3.x since. Nobody should have to know that theirs is a copy. With `WACKCHATTER_LIBRARY` set it stays as it is.
- **Copying a 3.x library over a new one is `backup::begin_with`.** What somebody already did in the new one stays, as when it is brought up to date.
- **SillyTavern's folder is found from anywhere in it** (`library::Tavern`): its root, `data`, somebody's folder in that, or an old `public`. Cards, presets and lorebooks come along, each through the same way in as a dropped file. Its chats, personas and regex scripts don't yet.
- **In a folder that is synced, `chats.db` keeps no write-ahead log.** iCloud and the rest upload the two files apart.
- Care for the library runs on the engine's own thread where nobody can do anything beside it (moving, renewing), and on another where they can (packing, measuring).
- What couldn't be read of a chat's cast is told when it opens (`Cast::problems`, `Cast::lacks`).
- How long each part of a reply took goes into the message, as 3.3 writes it. What was sent is kept for the last ten, in memory only.

## The Studio (`app::studio`, `engine::studio`, `story::card::work`)

Where somebody writes a card by hand: `desk` is every card, `bench` the one that is open, a section at a time. It is a place of its own like the Co-Creators' page, in the colours of the card on it.

- **It writes by itself,** a moment after somebody stops. There is no button for it. "Changes" in the island compares with how the card was when it was opened, and puts back one thing or all of it, lore entries that were deleted included.
- **Everything somebody does is an `Edit`,** done here at once (`App::recraft`) and in the engine right after. The fields follow the engine again once it has heard everything. A new kind of thing on a card is a new `Edit`, a `Part` in `since.rs`, and a `Spot` if somebody types in it.
- **Greetings and updates have a number for as long as the card is open** (`Work`). The format gives them none, and moving one would look like changing all of them.
- **The name is the file,** so it only counts once somebody leaves its field. Renaming, moving and deleting take chats, sessions, settings, colours and the portrait along (`library::rename`, `Settings::follow_character`), and `Stamp::names` remembers it for the next time a 3.x copy is renewed.
- **A card that can't be written stays open,** says why, and can be tried again. Nothing leads away from it but a chat.
- Its lorebook is the Lorebooks tool's own editor on another book (`Tome::Studio`). In the tool, a card's book can only be read.
- What was only written again keeps its portrait (`Pictures::also`), or every pause would make it blink.
- Examples are shown as conversations where all of them are `<START>` and lines of `{{user}}:` and `{{char}}:` (`card::talk`). Anything else is only shown as it is written, because something would be lost.

## The Arena (`app::arena`, `engine::arena`, `story::arena`)

Models answer the same line without their names, somebody picks, and the leaderboard follows from that. It is a place of its own in the app's lime, with 3.3's four parts: `board` and its `numbers`, the `room` where rounds are played, the `cups`, and `setup`. The pool stands in the island.

- **The rules are in `story::arena`** and held to 3.3's answers: how ratings move, who is drawn, how sure a rating is, how a bracket goes. Everything on the board is worked out from the rounds again (`Board`), never stored.
- **The window doesn't know who wrote what until the vote.** `Reply::by` is `None` until then, a failed reply only says that it failed, and with "Hold the writing" on nothing of either is handed over before both are done. A new thing about a reply belongs in `By`.
- **A `Bout` is played in a `Ring`:** the blind round, the ones side by side with names, and a match of a tournament. One can be written in each at once, and goes on when somebody leaves.
- An undecided round waits for whoever comes back. A match that lost a reply begins again.
- **A sitting** is every round up to now with no long break in between. It ends by itself.
- "The numbers" are one `memo` for as long as the board is the same, because they are hundreds of shapes. How sure a rating is takes longer than a frame, so it comes a moment after the rest (`Board::sure`).
- Whatever comes in some way of its own, like the names once a round is decided, has to be in `App::arena_brings`. News from the engine moves nothing by itself.

## The Co-Creators (`engine::cocreator`)

A model works on a card or a preset with its tools, and every edit shows at once and can be undone. The library only changes when the person saves. 3.3's fenced blocks and JSON patches are gone.

- **A request is the last one with something added to its end.** Nothing that was sent may change, or be sent differently. The cache is lost with it, and the newest Claude refuse a request whose earlier part isn't what they thought about. A summary starts the conversation again, and then what they thought before is left out.
- **The draft is shown once.** After that the model's own edits keep it current, and an `<app-note>` says what others did. A tool that changes something says so in its answer.
- **A session is its file.** Everything that happens is an `Entry`, written before anything else comes of it, and `Now` follows from the entries alone. Something new a session can do is a new entry. Changing what an old one means changes sessions people have.
- **Every call gets one answer,** in the same line as the edit it made. An answer that says no also says what would work: that is what gets the next try right.
- Blocks go by name and greetings by the number the person sees, never by a place in a list.
- `card.md` is the designer's text, and a person can write their own. `card_work.md` and `preset.md` say how the app works, and change with the tools.
- `cargo test -p wackchatter-engine --test cocreator -- --nocapture` plays ten turns on a card and on a large preset, and prints what they would cost. After the first, a request may read no less than 85% from the cache. `cargo run -p wackchatter-engine --example live -- card --library <a copy> --model <id>` does it with a real model, and `preset` and `chat` try the other two.

### Sessions (`engine::service::sessions`, `library::sessions`)

- **A session is a folder** below `cocreator/sessions`: `session.jsonl` is the truth. `about.json` is what the list says of it and is made again when it is out of date, `tests.json` is the bench, `side.json` the side chat, `portrait.png` a picture that isn't on the card yet.
- **It goes on whether anybody looks or not,** as a chat does. The window sends `Sit` to open and leave one and `Work` to do something in it, and draws the `Session` that comes back.
- **The draft belongs to the session.** What somebody types there becomes one edit once they pause. A field only follows the draft after the engine has heard what was sent (`App::follow_draft`).
- **Undoing takes back where something was done,** also with later edits elsewhere. If a newer one changed the same words, that one has to go first, and the answer says so. Lists are merged item by item, and one with nothing on it counts as none (`Draft::undoing`).
- **Going back** to before a message leaves it and all after it out of what the model reads, with the edits it made. Edits by hand stay.
- **Saving compares three versions:** the card as the session took it, the draft, and the library now. What only one side changed goes in. Where both did, nothing is written until somebody has chosen.
- **Lore entries go into the card's own book only.** The designer's decision: never into one of the library's.
- **3.3's sessions come along** when the list is asked for, once each: conversation, draft, settings, portrait and side chat. `from-3.json` says which one it was, and stays when somebody deletes it, or it would be back the next time.

### Beside a session

- **The side chat** (`cocreator/side.rs`) is a request of its own without tools. What it sees is written down when it begins and never changes, or none of it would come from the cache. Its model has to be picked: it never takes the chat's.
- **Examples:** a card goes into the conversation whole, once, and again only if somebody shows more of it or it was changed (`Known`). A preset is only named, and the model looks blocks up in it.
- **Cards are picked for a session, presets for all of them.** Whatever is in `reference-presets`, and whichever of their own somebody added (`coCreator/referencePresets`), is there in every session about a preset. Nobody has to remember to attach it.
- **What holds for all sessions** (`engine::workshop`, the settings under `coCreator`) holds for one that is open too, from its next request on, unless it has its own. Other instructions make a model read the whole conversation anew once, and the interface says so.
- **The bench** tries a preset with its changes and without them. It is a chat like any other that is in no library, and no reply on it changes the draft.

### The page (`crates/app/src/cocreator.rs`)

- Three columns for a preset, two for a card, one with a switch in a narrow window. The side chat stands in the conversation's place while it is open.
- **A text that is being written is drawn line by line** (`field::arriving`), so only its last line is laid out again for every word. In one piece it missed its frames. Measure with `session_cost`.
- What changed is lit where it stands, and `Undo` stands beside it. Marks are only painted, so nothing moves when they go.
- It has the app's lime and not a character's colours, as it is a place of its own like Home.
- The list of sessions is about characters, presets or both, and offers to begin only what it is about. A session leads back to it as it was.

## Code

- Keep comments for what the code can't say: why, what breaks otherwise, where a rule comes from. Everyday words.
- `serde_json` keeps keys in order, and unknown keys survive every read and write. That is what lets somebody else's card, preset or book come back out unharmed.
- `story::js` holds what JavaScript does differently with text, numbers and JSON. Use it wherever 3.3 or SillyTavern would have got its answer from the browser.
- A test sits next to the rule it pins. When touching a format, write the test first.

---

# Behaviour carried over from 3.3

These rules were checked against SillyTavern where they apply. Breaking one corrupts libraries or silently changes what a preset does. Where a part isn't ported yet, its name in 3.3 is given so it can be found.

## Character cards (`server/lib/card.ts`)

- A PNG carries `chara` (V2) and `ccv3` (V3) `tEXt` chunks, keyword-matched case-insensitively. **Read `ccv3` first; write both.**
- Fields live at top level and under `data.*`, and are kept in step. **Unknown keys survive**: an edit is merged onto the parsed original, never rebuilt from a field list.
- **The PNG filename is the identity**, never the folder. Resolve by searching the tree. Chats, dialogue colours and backups key on the bare filename.
- Always write `character_book.extensions`, even as `{}`.
- **`data.updates` is our own changelog field**: entries `{ label?, text }`, newest first, with no V1 mirror and no SillyTavern counterpart. Clean it when present, never add it when absent. It is for people only and nothing in the prompt reads it.

## Presets (`shared/prompt/preset-io.ts`)

- `enabled` lives on the **prompt order entry**, never on the prompt. The live order is `character_id: 100001`. A `100000` entry is legacy: preserve it, never read it. Array order is the order shown.
- Write four-space JSON with no trailing newline. All 12 built-in prompts must be present, markers carry no `content`, and unknown keys survive.
- `role: "documentation"` is ours: notes for people, preserved everywhere, shown to the Preset Co-Creator and dropped before a prompt is assembled. Built-in markers never use it.

## Macros (`story::macros`)

- They run per prompt and per message, never over a joined string. `{{random}}` re-rolls each time; `{{pick}}` is the seeded one that stays put.
- **One runtime per request, whose variables are kept.** Drawing a greeting or running a display script uses a fresh one that is thrown away, so scrolling can never change a variable.
- **What a card or a persona says is filled in where another text names it,** as in SillyTavern: `{{scenario}}` in a preset, with `{{user}}` in the scenario. 3.3 sent the braces. It happens once, and a card's text isn't put into another one of its own.
- **Your text resolves once, when it is sent**, never on edit, so `{{char}}` survives in edited text.
- `{{roll}}` is droll's `NdM±K`, and the caps on dice and sides are mandatory.
- Only `{{…}}` counts as an unresolved macro. It stays in the text and is reported.

## Prompts (`story::prompt`, `engine::cast`)

- **What fits is the model's to say.** `openai_max_context` stays in the preset for SillyTavern and is never read as a limit. The window comes from WackCore's catalogue, and where nobody knows it, everything goes in. Only when a chat has outgrown its model does anything give way: first lore beyond its share, then examples, then the oldest messages.
- History packs **newest first**, and the newest message always goes. Once anything is dropped, the start snaps forward to a stable boundary, about a tenth of the history's own room apart, so a full chat keeps its start for many turns and its cache survives. The snap never passes the latest message of yours that fitted.
- **Order matters, because macros leave variables behind.** Prompts are filled in the preset's order, then what goes in at a depth, then the examples, then the messages from the newest back.
- `injection_position: ABSOLUTE` goes in at `injection_depth` (0 is after the last message). Ties go by `injection_order`, low to high, then assistant, user, system.
- A card's `system_prompt` and `post_history_instructions` override `main` and `jailbreak` unless `forbid_overrides`, and `{{original}}` in them is the preset's text, once. `is_system` is hidden from the prompt and still shown.
- `continue` reshapes the finished array: `continue_prefill` moves the partial reply to the end, otherwise `continue_nudge_prompt` is appended. `continue_postfix` is the join.
- Guidance is a depth injection, `{{input}}` a macro of one request, standing guides live in the chat's metadata, and both go in last. Impersonate appends `impersonation_prompt` **dead last** and writes to the composer. Recap (`story::recap`) uses no card, persona, lore, memory or macros.
- Where it differs from 3.3 on purpose, `prompt/build/tests.rs` says so. Anything else is a mistake.
- `story::tokens` counts exactly for OpenAI's models. For all others it is a guess, as in SillyTavern, and what the provider reports afterwards is the truth.

## Regex scripts (`story::regex`)

- SillyTavern's format, and an imported script comes back out byte for byte.
- `markdownOnly` and `promptOnly` mean "runs on the transcript" and "runs on the prompt". Both does both, neither does nothing here.
- **A bare pattern gets no flags**: `foo` replaces the first match, `/foo/g` every one. Flags nobody knows make the whole text the pattern, slashes included.
- Only `$N` and `$<name>` are captures. Trim strings reach captures only. Depth limits are inclusive, 0 is the newest message, and a hidden or blank message holds no place.
- They run **after** macros. A message they empty is dropped from the prompt.
- Not wired: slash commands, lore, scripts embedded in cards, and text that is still streaming.

## Lorebooks (`story::lore`)

- A card's `character_book` (`entries` as a list) and a standalone book (`entries` keyed by uid) differ: `key`↔`keys`, `keysecondary`↔`secondary_keys`, `order`↔`insertion_order`, `disable`↔`!enabled`. **Everything else lives in `entries[i].extensions`**, `useProbability` and `selectiveLogic` included. Those spellings are load-bearing.
- **`extensions.position` wins on read.** Writing a card's book starts from the original data so unknown keys survive. The next uid is one past the highest in the live entries **and** the original data.
- `order` is a **weight** (higher is closer to the chat); `displayIndex` is a **position in the list**.
- The scan joins messages newest first with `\n\x01` and starts with `\x01`, which whole-word matching depends on. `vectorized: true` leaves an entry out.
- Chance is seeded on the chat and its last message of yours, so a swipe sees the same lore, and a skipped draw isn't used up.
- **All the lore a chat sets off goes in.** `worldInfo.budget`, a share of the window, only holds when the whole prompt doesn't fit. `budgetCap` is a limit somebody set themselves, and always holds.
- Keys are typed as one line with commas (`lore::split`, `lore::join`). A comma in the middle of `/…/` belongs to the pattern.
- `use_regex` is written and ignored: a key is a regex when it reads as `/…/flags`.

## Messages

- **`mes` is derived, never stored**: the text is `swipes[swipe_id]` and its details `swipe_info[swipe_id]`, and the two lists are the same length. Repair happens in one place, when a message is read.
- Only `kind = 'direct'` chats exist. Group chats from 2.x stay in the file, never listed, opened or deleted.
- A message of yours records its persona in `persona_id`: `null` is none and missing is not recorded. The two must not collapse.
- `hiddenBy` marks a message a memory hid. A person hiding or showing a message clears it.
- **Regenerate isn't a swipe:** regenerate replaces the reply and drops its alternates, a swipe past the end adds one and keeps them. A failed reply undoes exactly what starting it did.

## Story memory (`story::memory`)

- A chat has a summary or no memory, in `memoryMode`: `classic` or `off`.
- **3.3's Nexus isn't in 4.0.** The designer dropped it. A chat that had it (`nexus`) keeps what it knew, says so in the Memory tool and has no memory until somebody chooses one. Its data, its model and its settings are unknown keys like any other: never remove them.
- The summary is its own request, with no preset, lore or chat samplers, sized from its model's real context. The length somebody sets is something to aim at. What it covers is kept as **message fingerprints**, never ids. An automatic run starts only on growth seen in an open chat, and a failure never retries by itself.

## Personas (`server/lib/personas.ts`)

- The filename is an **opaque id**, so renaming one never orphans a chat. Names may collide.
- One persona is current, and the chat wins: a pick sets both the app's and the chat's, and opening a chat adopts the one it recorded.
- A variant is a whole persona linked by `variantOf`, one level deep. `variantLabel` never reaches a prompt.

## Providers (`shared/providers/`, `engine::model`)

- `crates/engine/tests/requests.rs` holds every request to what 3.3 sends for the same chat, and lists each difference with its reason. A new difference goes in there, or it is a mistake.
- **OpenRouter rewrites a chat on its way to Claude.** When a cache misses or a reply is cut, look at what it passed on, not only at what was sent: WackCore's `AGENTS.md` says how.
- `stop` is left out when empty, `seed` is sent only from 0 up, and no key means no `Authorization` header.
- `top_k`, `min_p`, `top_a` and `repetition_penalty` are OpenRouter's.
- **A preset's word for thinking becomes a level the model has** (`engine::model::level`): min and max are the model's own ends, the rest the nearest it lists. Only Claude before 4.6 is sold thinking by the token.
- A model can think for minutes before its first byte. `finish_reason: "error"` is a failure, never a finished reply, and a refusal or a filter is a filtered stop.
- **Never mark the end of a chat's prompt for the cache on every turn:** the author's note and the post-history prompt move, so it would be written every time and never read. Mark the end of the fixed prompt and the last message before the first injection, and the end itself only where a resend is likely.
- Count what the provider reported, and keep estimates apart. A reply whose provider said nothing about caching is unknown, not a miss.

## Models and connections (`engine::models`)

- **Models are picked, connections are not.** A connection is an endpoint, its key and its headers. Each feature holds its own model: chat, summary, Co-Creator, side chat and the bench. All but the side chat follow the chat's when empty.
- A key belongs to its endpoint, so changing the address drops it. Custom headers win over ours whatever their case, an empty one removes ours, and `{{key}}` stands for the stored key.
- **models.dev only hears from the app when somebody presses the picker's refresh.** Until then WackCore's own list says what a model is called, holds and costs. A connection is asked what it has when the picker opens, once per start, and its last answer is kept in the cache.
- What a server says about itself is believed over any list.
- **A local address says nothing about where its models are or what they cost:** it may be a proxy to somebody who charges. Never call one of them local, or free, for that.
- A key goes into its file and from there into requests to its own endpoint. The window only ever knows its last four letters.

## Arena and tournaments (`src/features/arena/`)

- Rounds are written once and the leaderboard replays them. Only blind rounds score, `bad` moves nothing, and ties lift both. Nothing that identifies a model is shown while it is masked, a failed reply's error included.
- A tournament is its own ladder: points double each stage, ties and `bad` roll again once, and then a winner must be picked.

## Quirks kept on purpose

- A lore key of several words skips whole-word matching, so `red dragon` matches inside `bored dragonfly`.
- The word boundary treats every non-Latin letter as a gap.
- `story::regex` lists the ones scripts depend on.

## TokenTrail

Usage goes to `~/.wackchatter/usage/v2/` as described in [the contract](docs/tokentrail-integration.md). Stats on Home opens it by its link (`engine::stats`). TokenTrail reads these files and the library, and never writes to them. It finds our library by itself, so where that is, `wackchatter.json` in it, the tables of `chats.db` and `cocreator/sessions/*/session.jsonl` can't change without it. `library.json` and `runtime.json` beside the usage are 3.3's: leave them alone. With `WACKCHATTER_LIBRARY` set, nothing is written there, so set it for whatever is only a try.

It opens a card or a chat here by a link of ours (`engine::links`, `app::links`). Anybody can write one, so a link only ever leads somewhere, and what it names is looked up first. macOS hands them to the bundled app only, not to one from `cargo run`.
