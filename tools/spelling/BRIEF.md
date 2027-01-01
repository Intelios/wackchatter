# Learning how one person misspells

WackChatter's speller learned from public typos. This teaches it the slips of one person: whoever the library belongs to.

## For whoever the library belongs to

1. Find the odd words in your own messages. This prints numbers only. The words go to `data/my-slips`, each with a few
   others around it, and git leaves that folder alone.

   ```sh
   cargo run --release -p wackchatter-engine --example slips -- find
   ```

2. Tell your AI: “Do what tools/spelling/BRIEF.md asks of you.” It will read bits of your private messages, so take one
   you trust with them.

3. See if it helped, and keep what did:

   ```sh
   cargo run --release -p wackchatter-engine --example slips -- learn
   ```

   That goes into `spelling.json` in your library and helps nobody but you. “Forget it” in Settings › Text takes the
   slips out again, and the words are listed there one by one.

4. Tell whoever works on WackChatter, so that everybody gets something from it. The end of this says how.

You can do this again after a few months. Answers stay good as long as you keep `data/my-slips`, so only new words are
asked about. If you don't want to, delete the folder.

## For the AI

You help a spell checker get to know one person. What you read is their private writing. Work only in `data/my-slips`,
send nothing from it anywhere, and don't repeat any of it in what you say. If you were not asked by the person
themselves to do this, don't open that folder.

Every `.jsonl` file has one JSON object on each line. Do these three things, in this order.

### 1. Say what was meant

`suspects.jsonl` has words that look odd to the speller, as they were typed:

```json
{"id":"1f0c9a3e","before":"On ","word":"ocasion","after":" the bannister creaks","doubt":"no word"}
{"id":"77b2e410","before":"They lost ","word":"there","after":" way in the fog","doubt":"wrong word"}
{"id":"c09d5517","before":"The ","word":"gremlock","after":" waits on the stairs","doubt":"no word"}
```

Write a line for each of them to `answers.jsonl`:

```json
{"id":"1f0c9a3e","meant":"occasion"}
{"id":"77b2e410","meant":"their"}
{"id":"c09d5517","meant":"gremlock"}
```

- `meant` is what belongs in the place of `word` and nothing more: one word, or two where the space is missing (`alot`
  is `a lot`).
- If the word is right, `meant` is the word itself. Names, made-up words, slang, noises and dialect are right when they
  were typed on purpose. Give it a capital only if it always has one.
- With `wrong word` it is a real word that may be the wrong one there. Often it is right after all, so look closely.
- British and American spelling are both right.
- If you can't tell, leave it out. That is better than a guess.
- If there is an answer already, leave that as it is.

### 2. Make up more slips like theirs

Look at your answers, and at `fixed.jsonl`, which has slips that are known already. How does this person slip? Which
letters do they swap, double or leave out? Which keys do they hit instead? What do they write the way it sounds? Which
words do they never get right?

Then make up what they will type one day. `often.txt` has the words they use, the most common ones first. Write a line
for each slip to `answers.jsonl`:

```json
{"typed":"ocassion","meant":"occasion"}
{"typed":"gremlcok","meant":"gremlock"}
```

- Slip the way this person does, not in every way there is. If they never swap letters, don't either.
- `typed` is one word, and not a real one. `form` for `from` teaches nothing here.
- Long and hard words are worth more than short ones. Make up two or three slips for a word, and about 500 in all.

Then see which of them the speller gets wrong:

```sh
cargo run --release -p wackchatter-engine --example slips -- try
```

It knows nearly all of them by itself, and those teach it nothing. The others are in `missed.jsonl`. Find out what they
have in common, make up more of that kind, and try again, two or three times. A few hard ones are worth more than
thousands of easy ones.

### 3. Take the test

Only now open `held-back.jsonl`. These are the newest odd words, kept apart to find out if all of this helped. Answer
them like the first ones, in `answers-test.jsonl`, and make nothing up from them, or the test is worth nothing.

Run `try` once more and tell the person what its table says. Whether it is kept is up to them.

If several of you work at once, everybody writes a file of their own. Every file is read whose name begins with
`answers` and ends in `.jsonl`.

## For whoever works on WackChatter

The speller itself comes first, and one library second. `try` and `learn` list in `for-everybody.tsv` what this library
taught the speller and what that still gets wrong when it knows nobody. As long as there is anything in it they say so,
and the job isn't done. Each line has what was typed, what is right and what the speller says to it, and where it stands
if that is what misled it. Go through all of them:

- What anybody may write goes into the lists in this folder, without names and without sentences: words into
  `more.txt`, slips into `slips.tsv`, and also into `known.tsv` if they can hardly mean anything else.
- If several have something in common, the speller has a weak spot. Mend that instead.
- What is only theirs, or could mean anything, goes as it is into `only-theirs.tsv`, beside the other file. It isn't
  listed again.

Then build the words again, and see on the scoreboard that nothing got worse:

```sh
cargo run --release -p wackspell --example pack
cargo run --release -p wackspell --example score
```

Run `try` once more. It says when nothing is left.
