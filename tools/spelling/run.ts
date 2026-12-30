/**
 * Makes `crates/spell/words/en.words` from public lists and texts, all of it:
 *
 *     bun tools/spelling/run.ts            # from the start: 2.5 GB to fetch, then ten minutes
 *     bun tools/spelling/run.ts pack mix   # some of the steps, with everything before them as it was
 *
 * What it fetches and makes on the way is in `data/spelling`, which git leaves alone and which can be deleted
 * afterwards. What people can change by hand is beside this file:
 *
 * - `more.txt`: words no list has. `doubt.txt`: words that lists let pass, and that are slips to most people.
 * - `slips.tsv`: how people slip. `mixed.txt`: right words they take for each other.
 * - `known.tsv`: what they mean where the letters alone don't tell. The speller knows it by heart.
 * - `everyday.tsv`, `places.tsv`, `right.txt`: only for the scoreboard, which asks a speller that knows nothing by heart.
 */

import { join } from 'node:path';
import { $ } from 'bun';

process.chdir(join(import.meta.dir, '../..'));
const example = (name: string, ...args: string[]) => $`cargo run --release -p wackspell --example ${name} -- ${args}`;

const STEPS: Record<string, () => Promise<unknown>> = {
  fetch: () => $`bun tools/spelling/fetch.ts`,
  words: () => $`bun tools/spelling/words.ts`,
  texts: () => $`bun tools/spelling/texts.ts`,
  count: () => example('count'),
  kinds: () => example('kinds'),
  // Twice, because only with words can it tell which of the slips are none.
  pack: () => example('pack', 'slips', 'words').then(() => example('pack')),
  mix: () => example('mix'),
  // Once more, with what the last step learned.
  whole: () => example('pack', 'whole'),
  score: () => example('score'),
};

const asked = process.argv.slice(2);
for (const [name, step] of Object.entries(STEPS)) if (asked.length === 0 || asked.includes(name)) await step();
