/**
 * Fetches the public lists and texts that the speller is made from into `data/spelling/from`.
 *
 *     bun tools/spelling/fetch.ts [name…]
 *
 * What is there already stays. Of Google's fiction books, which take most of a gigabyte, only how often each word
 * was in them since 1980 is kept.
 */

import { existsSync, mkdirSync, renameSync } from 'node:fs';
import { join } from 'node:path';

const FROM = join(import.meta.dir, '../../data/spelling/from');
const FACE = 'https://huggingface.co/datasets';
const MITTON = 'https://titan.dcs.bbk.ac.uk/~roger';

const FILES: Record<string, string> = {
  // Words, and which of them are British and which American. Free to use with its notice.
  'scowl.tar.gz': 'https://downloads.sourceforge.net/wordlist/scowl-2020.12.07.tar.gz',
  'esdb.txt': 'https://raw.githubusercontent.com/en-wl/wordlist/rel-2026.02.25/data/scowl-pre.txt',
  // How common words are, and which go together. MIT.
  'symspell.txt': 'https://raw.githubusercontent.com/wolfgarbe/SymSpell/master/SymSpell/frequency_dictionary_en_82_765.txt',
  'symspell-pairs.txt':
    'https://raw.githubusercontent.com/wolfgarbe/SymSpell/master/SymSpell/frequency_bigramdictionary_en_243_342.txt',
  // Dialogues (CC BY 4.0) and stories (Apache 2.0), to count what goes together in.
  'soda.parquet': `${FACE}/allenai/soda/resolve/main/train.parquet`,
  'soda-test.parquet': `${FACE}/allenai/soda/resolve/main/test.parquet`,
  'stories-0.parquet': `${FACE}/HuggingFaceTB/cosmopedia/resolve/main/data/stories/train-00000-of-00043.parquet`,
  'stories-1.parquet': `${FACE}/HuggingFaceTB/cosmopedia/resolve/main/data/stories/train-00001-of-00043.parquet`,
  // Roleplay and stories that models wrote, under free licences (Apache 2.0, MIT, CC BY 4.0), for the same.
  'roleplay-bench.jsonl': `${FACE}/MiniMaxAI/role-play-bench/resolve/main/data/en/dialogues.jsonl`,
  'roleplay-realm.parquet': `${FACE}/IlyaGusev/gpt_roleplay_realm/resolve/main/data/en-00000-of-00001-6291ef0dc79c47ed.parquet`,
  'roleplay-aesir.parquet': `${FACE}/beyoru/Aesir-Character-CoT-roleplay/resolve/main/data/train.parquet`,
  'roleplay-anime.jsonl': `${FACE}/zerofata/Roleplay-Anime-Characters/resolve/main/dataset.jsonl`,
  'writing-sonnet.jsonl': `${FACE}/Crownelius/Creative-Writing-Sonnet4.6-Cleaned/resolve/main/data/train.jsonl`,
  'writing-sonnet-2.jsonl': `${FACE}/Crownelius/Creative-Writing-Sonnet4.6-800x/resolve/main/dataset.jsonl`,
  'writing-gemini.jsonl': `${FACE}/Crownelius/Creative-Writing-Gemini3Pro-2700x/resolve/main/dataset.jsonl`,
  'writing-kimi.jsonl': `${FACE}/Crownelius/Creative-Writing-KimiK2.5-Cleaned/resolve/main/data/train.jsonl`,
  'writing-qwen.jsonl': `${FACE}/Crownelius/Creative-Writing-Qwen3.5Plus-2000x/resolve/main/dataset.jsonl`,
  'writing-high.jsonl': `${FACE}/Crownelius/Creative-Writing-High-Quality-1300x/resolve/main/data/train.jsonl`,
  'writing-two.jsonl': `${FACE}/Crownelius/Creative-Writing-Part-Two/resolve/main/data/train.jsonl`,
  'writing-vellum.jsonl': `${FACE}/lemon07r/VellumK2T-Fiction-SFT-01/resolve/main/dataset.jsonl`,
  'writing-50k.jsonl': `${FACE}/stindardlogic/creative-writing-sft-50k/resolve/main/creative-writing-sft-50k.jsonl`,
  'writing-figaro.parquet': `${FACE}/nchapman/figaro-creative-writing/resolve/main/data/train-00000-of-00001.parquet`,
  'writing-tele.jsonl': `${FACE}/telecomadm1145/creative_writing/resolve/main/finetune_dataset_2.jsonl`,
  // Slips somebody really made. Only what is learned from them goes into the app.
  'github.parquet': `${FACE}/chirunder/github_typo_corrections/resolve/main/data/train-00000-of-00001-aeb59e07ad0a4436.parquet`,
  'wikipedia.dat': `${MITTON}/wikipedia.dat`,
  // For tests, and nothing else.
  'aspell.dat': `${MITTON}/aspell.dat`,
  'birkbeck.dat': `${MITTON}/missp.dat`,
  'holbrook.dat': `${MITTON}/holbrook-missp.dat`,
  'holbrook-tagged.dat': `${MITTON}/holbrook-tagged.dat`,
};
const FICTION = 'http://storage.googleapis.com/books/ngrams/books/20200217/eng-fiction/1-00000-of-00001.gz';

mkdirSync(FROM, { recursive: true });
const asked = process.argv.slice(2);
const wanted = (name: string) => (asked.length === 0 || asked.includes(name)) && !existsSync(join(FROM, name));

/** Written beside its place first, so that half a file is never taken for a whole one. */
async function fetchTo(name: string, url: string) {
  const [to, part] = [join(FROM, name), join(FROM, `${name}.part`)];
  const answer = await fetch(url);
  if (!answer.ok || !answer.body) throw new Error(`${name}: ${answer.status}`);
  const file = Bun.file(part).writer();
  let bytes = 0;
  for await (const chunk of answer.body) {
    file.write(chunk);
    bytes += chunk.length;
  }
  await file.end();
  const said = Number(answer.headers.get('content-length') ?? bytes);
  if (!answer.headers.get('content-encoding') && said !== bytes) throw new Error(`${name}: ${bytes} of ${said} bytes`);
  renameSync(part, to);
  console.log(`${name}: ${(bytes / 1e6).toFixed(1)} MB`);
}

/** `word⇥year,times,books⇥…`, one word to a line. Those with a part of speech have it after `_`. */
async function countFiction() {
  const answer = await fetch(FICTION);
  if (!answer.ok || !answer.body) throw new Error(`fiction: ${answer.status}`);
  const lines = answer.body.pipeThrough(new DecompressionStream('gzip')) as ReadableStream<Uint8Array>;
  const out = Bun.file(join(FROM, 'fiction.tsv.part')).writer();
  const [TAB, END, COMMA] = [9, 10, 44];
  const text = new TextDecoder();
  let rest = new Uint8Array(0);
  let kept = 0;
  const take = (line: Uint8Array) => {
    const end = line.indexOf(TAB);
    if (end < 1 || end > 40) return;
    // Only words: letters, and what stands in the middle of some.
    for (let n = 0; n < end; n++) {
      const byte = line[n]!;
      if (!((byte >= 97 && byte <= 122) || (byte >= 65 && byte <= 90) || byte === 39 || byte === 45 || byte > 127)) return;
    }
    let count = 0;
    let at = end + 1;
    while (at < line.length) {
      let year = 0;
      while (line[at] !== COMMA) year = year * 10 + line[at++]! - 48;
      at++;
      let times = 0;
      while (line[at] !== COMMA) times = times * 10 + line[at++]! - 48;
      while (at < line.length && line[at] !== TAB) at++;
      at++;
      if (year >= 1980) count += times;
    }
    if (count < 300) return;
    out.write(`${text.decode(line.subarray(0, end))}\t${count}\n`);
    kept++;
  };
  for await (const chunk of lines) {
    let bytes = chunk;
    if (rest.length) {
      bytes = new Uint8Array(rest.length + chunk.length);
      bytes.set(rest);
      bytes.set(chunk, rest.length);
    }
    let start = 0;
    for (let end = bytes.indexOf(END); end >= 0; end = bytes.indexOf(END, start)) {
      take(bytes.subarray(start, end));
      start = end + 1;
    }
    rest = bytes.slice(start);
  }
  await out.end();
  renameSync(join(FROM, 'fiction.tsv.part'), join(FROM, 'fiction.tsv'));
  console.log(`fiction.tsv: ${kept} words`);
}

// A few at a time.
const all = Object.entries(FILES).filter(([name]) => wanted(name));
await Promise.all([0, 1, 2, 3].map(async () => {
  for (let next = all.shift(); next; next = all.shift()) await fetchTo(...next);
}));
if (wanted('fiction.tsv')) await countFiction();
