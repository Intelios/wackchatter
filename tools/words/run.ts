/**
 * Packs OpenAI's two word lists, which tokens are counted with, into the files the app carries.
 *
 *     bun tools/words/run.ts <folder>
 *
 * The folder holds `cl100k_base.tiktoken` and `o200k_base.tiktoken`, from
 * https://openaipublic.blob.core.windows.net/encodings/. A line there is a word in base64 and its
 * place in the list. Packed, a word is its length in one byte and then its own bytes, in order:
 * half the size, and the app has nothing to decode.
 */

import { join } from 'node:path';

const [folder] = process.argv.slice(2);
if (!folder) throw new Error('Say which folder holds the two lists.');

/** What OpenAI's own tiktoken expects them to be. */
const LISTS = {
  cl100k: '223921b76ee99bde995b7ff738513eef100fb51d18c93597a113bcffe865b2a7',
  o200k: '446a9538cb6c348e3516120d7c08b09f57c36495e2acfffe59a5bf8b0cfb1a2d',
};

for (const [name, expected] of Object.entries(LISTS)) {
  const list = await Bun.file(join(folder, `${name}_base.tiktoken`)).bytes();
  const found = new Bun.CryptoHasher('sha256').update(list).digest('hex');
  if (found !== expected) throw new Error(`${name} is not the list OpenAI published.`);

  const packed: Uint8Array[] = [];
  for (const [place, line] of new TextDecoder().decode(list).trim().split('\n').entries()) {
    const [word, rank] = line.split(' ');
    const bytes = Buffer.from(word!, 'base64');
    if (Number(rank) !== place || bytes.length > 255) throw new Error(`${name} has something new at ${place}.`);
    packed.push(Uint8Array.of(bytes.length), bytes);
  }
  const to = join(import.meta.dir, `../../crates/story/src/tokens/${name}.words`);
  console.log(`${name}: ${packed.length / 2} words, ${await Bun.write(to, Buffer.concat(packed))} bytes`);
}
