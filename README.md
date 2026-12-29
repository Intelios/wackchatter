# Wack**Chatter**

Roleplay and character chat with cloud models, using your own API keys. Your character cards and presets from [SillyTavern](https://github.com/SillyTavern/SillyTavern) import without conversion.

![Chat view](images/chat.png)

**WackChatter 4** is a Mac app, rewritten in Rust. On Windows, or to keep it in your browser, use version 3.3 from [`3.0-Legacy`](https://github.com/Intelios/WackChatter/tree/3.0-Legacy).

## What changes in 4

- One Mac app, with no browser, server or install script. Windows comes after the Mac version is finished.
- A transcript that holds the whole chat and scrolls through all of it at once.
- Co-Creators that edit your draft directly, with undo, and send only what changed.
- Each model's real context size and reasoning options, from [WackCore](https://github.com/Intelios/WackCore).
- It works on a copy of your library. Your 3.3 library is only ever read.

## Building it

You need a Mac and [Rust](https://rustup.rs).

```sh
cargo run -p wackchatter --release
```

If this folder held version 3 before, `git switch 3.0-Legacy` brings that back. Your library stays where it is either way.

[AGENTS.md](AGENTS.md) describes how it is put together and the rules that keep other people's cards and presets working.

## Acknowledgements

This app wouldn't exist without [SillyTavern](https://github.com/SillyTavern/SillyTavern). No code was taken from it, but its formats, design decisions and years of community problem-solving taught me most of what I know about building a chat frontend. If you haven't tried it, you should.

Several SillyTavern extensions directly inspired features here:

- [Guided Generations](https://github.com/Samueras/GuidedGenerations-Extension) by Samueras: steering a reply without editing the transcript
- [Moonlit Echoes](https://github.com/RivelleDays/SillyTavern-MoonlitEchoesTheme) by RivelleDays: a beautiful theme that influenced the visual direction
- [Smart Dialogue Colorizer](https://github.com/b4bysw0rld/SillyTavern-Smart-Dialogue-Colorizer): dialogue coloured from the avatar, reimplemented natively

The interface is drawn with [Rune](https://github.com/anomalyco/rune) and set in [Instrument Sans](https://github.com/Instrument/instrument-sans) and [Bricolage Grotesque](https://github.com/ateliertriay/bricolage), both under the SIL Open Font License.

## Licence

[GNU Affero General Public License v3.0](LICENSE): free to use, fork and modify, but derivatives must stay open source and give credit.
