# Where the words come from

`en.words` holds words with how common they are and what kind of word they are, how people slip, and which words go
together. All of it was counted or learned from these, by `bun tools/spelling/run.ts`:

- **Which words there are, and which of them are British or American**: the English Speller Database (SCOWL) by Kevin
  Atkinson and others, https://github.com/en-wl/wordlist. Its notice is in `SCOWL.txt`.
- **How common they are**: the word list of SymSpell by Wolf Garbe, https://github.com/wolfgarbe/SymSpell (MIT), and the
  Google Books Ngram Corpus, English Fiction, 2020, https://books.google.com/ngrams (CC BY 3.0).
- **Which go together, and how common they are when people talk**: SODA by the Allen Institute for AI,
  https://huggingface.co/datasets/allenai/soda (CC BY 4.0), and the stories of Cosmopedia by Hugging Face,
  https://huggingface.co/datasets/HuggingFaceTB/cosmopedia (Apache 2.0).
- **The same in roleplay and stories**: MiniMaxAI/role-play-bench, beyoru/Aesir-Character-CoT-roleplay,
  zerofata/Roleplay-Anime-Characters, stindardlogic/creative-writing-sft-50k, nchapman/figaro-creative-writing, and
  Crownelius/Creative-Writing-Sonnet4.6-Cleaned and -KimiK2.5-Cleaned (Apache 2.0); IlyaGusev/gpt_roleplay_realm
  (CC BY 4.0); lemon07r/VellumK2T-Fiction-SFT-01, telecomadm1145/creative_writing, and
  Crownelius/Creative-Writing-Gemini3Pro-2700x, -Qwen3.5Plus-2000x, -High-Quality-1300x, -Part-Two and
  -Sonnet4.6-800x (MIT). All of them on https://huggingface.co/datasets.
- **How people slip**: Wikipedia's list of common misspellings as collected by Roger Mitton,
  https://titan.dcs.bbk.ac.uk/~roger/corpora.html, and corrections on GitHub from the GitHub Typo Corpus by Masato
  Hagiwara and Masato Mita, https://github.com/mhagiwara/github-typo-corpus. Only likelihoods were learned from them.

- **What people mean where the letters alone don't tell**, words that no list has, and words that people mix up: by hand,
  in `tools/spelling`.

No text of any of them is in here. The scoreboard also uses Mitton's other collections (Aspell, Holbrook, Birkbeck).
Nothing was learned from those.
