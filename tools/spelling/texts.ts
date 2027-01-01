/**
 * Writes the dialogues and stories as plain text, a paragraph to a line, to count words and pairs in, and takes the
 * slips out of what people corrected on GitHub:
 *
 *     typed ⇥ meant ⇥ the line it was in, as it was corrected
 *
 * Some of each is held back, and is only ever tested on.
 */

import { existsSync, mkdirSync, readdirSync } from 'node:fs';
import { join } from 'node:path';

import { asyncBufferFromFile, parquetMetadataAsync, parquetReadObjects } from 'hyparquet@1.35.3';

const DATA = join(import.meta.dir, '../../data/spelling');
/** Rows at a time. All of a file at once is more than fits. */
const SOME = 200_000;

mkdirSync(join(DATA, 'text'), { recursive: true });

async function* rows(name: string, columns: string[]) {
  const file = await asyncBufferFromFile(join(DATA, 'from', name));
  const metadata = await parquetMetadataAsync(file);
  const count = Number(metadata.num_rows);
  for (let start = 0; start < count; start += SOME) {
    yield* await parquetReadObjects({ file, metadata, columns, rowStart: start, rowEnd: Math.min(start + SOME, count) });
  }
}

const lines = (text: string) => text.split(/\s*\n\s*/).map((line) => line.trim()).filter(Boolean);

async function talk(from: string, to: string) {
  const out = Bun.file(join(DATA, 'text', to)).writer();
  for await (const row of rows(from, ['dialogue', 'narrative'])) {
    for (const said of [row.narrative, ...row.dialogue] as string[]) for (const line of lines(said ?? '')) out.write(`${line}\n`);
  }
  await out.end();
}

async function stories(from: string[], to: string, test: string) {
  const [out, held] = [to, test].map((name) => Bun.file(join(DATA, 'text', name)).writer()) as [Bun.FileSink, Bun.FileSink];
  let n = 0;
  for (const name of from) {
    for await (const { text } of rows(name, ['text'])) {
      const writer = n++ % 40 === 0 ? held : out;
      for (const line of lines(text as string)) writer.write(`${line}\n`);
    }
  }
  await out.end();
  await held.end();
}

/** All that somebody said or wrote in a row, however it is laid out. What a model was told to be is no story. */
function* said(row: unknown, key = ''): Generator<string> {
  if (typeof row === 'string') {
    // A conversation written down inside of another.
    if (key === 'dialogue' && row.startsWith('[{')) yield* said(JSON.parse(row));
    if (['content', 'response', 'output', 'value', 'text', 'story', 'completion', 'chosen', 'greeting', 'context'].includes(key)) yield row;
  } else if (Array.isArray(row)) {
    for (const one of row) yield* said(one, key);
  } else if (row && typeof row === 'object') {
    const { role, from } = row as { role?: string; from?: string };
    if (role === 'system' || from === 'system') return;
    for (const [key, one] of Object.entries(row)) yield* said(one, key);
  }
}

/** Roleplay and stories by models. Every twentieth is held back. */
async function fiction(to: string, test: string) {
  const [out, held] = [to, test].map((name) => Bun.file(join(DATA, 'text', name)).writer()) as [Bun.FileSink, Bun.FileSink];
  let n = 0;
  for (const name of readdirSync(join(DATA, 'from')).filter((name) => /^(roleplay|writing)-.*\.(jsonl|parquet)$/.test(name)).sort()) {
    let words = 0;
    const take = (row: unknown) => {
      const writer = n++ % 20 === 0 ? held : out;
      for (const text of said(row)) {
        // Another alphabet, or a program.
        const letters = text.match(/[a-z]/gi)?.length ?? 0;
        if (letters < 0.6 * text.length) continue;
        for (const line of lines(text)) {
          writer.write(`${line}\n`);
          words += line.split(' ').length;
        }
      }
    };
    if (name.endsWith('.jsonl')) {
      for (const line of (await Bun.file(join(DATA, 'from', name)).text()).split('\n')) if (line) take(JSON.parse(line));
    } else {
      const file = await asyncBufferFromFile(join(DATA, 'from', name));
      const metadata = await parquetMetadataAsync(file);
      const top: string[] = [];
      const skip = (at: number): number => {
        let next = at + 1;
        for (let n = 0; n < (metadata.schema[at]!.num_children ?? 0); n++) next = skip(next);
        return next;
      };
      for (let at = 1; at < metadata.schema.length; at = skip(at)) top.push(metadata.schema[at]!.name);
      const wanted = top.filter((one) => ['messages', 'dialogues', 'example_dialogue', 'greeting', 'context'].includes(one));
      for (const row of await parquetReadObjects({ file, metadata, columns: wanted })) take(row);
    }
    console.log(`${name}: ${words} words`);
  }
  await out.end();
  await held.end();
}

const WORD = /[\p{L}'’]+/gu;

/** The one word that is another, if everything else is the same. */
function slip(before: string, after: string): [string, string] | undefined {
  const [was, is] = [before.match(WORD) ?? [], after.match(WORD) ?? []];
  if (was.length !== is.length || before.replace(WORD, '') !== after.replace(WORD, '')) return undefined;
  const other = was.flatMap((word, n) => (word === is[n] ? [] : [n]));
  if (other.length !== 1) return undefined;
  return [was[other[0]!]!, is[other[0]!]!];
}

async function slips(from: string, to: string) {
  const known = new Set<string>();
  for (const line of (await Bun.file(join(DATA, 'words.tsv')).text()).split('\n')) known.add(line.split('\t')[0]!.toLowerCase());
  const out = Bun.file(join(DATA, to)).writer();
  let count = 0;
  for await (const { text, correction } of rows(from, ['text', 'correction'])) {
    const found = slip(text ?? '', correction ?? '');
    if (!found) continue;
    const [typed, meant] = found.map((word) => word.toLowerCase().replaceAll('’', "'")) as [string, string];
    // Somebody who changed their mind about a word made no slip.
    if (known.has(typed) || !known.has(meant) || meant.length < 3) continue;
    out.write(`${typed}\t${meant}\t${lines(correction as string).join(' ')}\n`);
    count++;
  }
  await out.end();
  console.log(`${count} slips from GitHub`);
}

const wants = (name: string) => process.argv.length < 3 || process.argv.includes(name);
const there = (...names: string[]) => names.every((name) => existsSync(join(DATA, 'from', name)));
if (wants('slips') && there('github.parquet')) await slips('github.parquet', 'github.tsv');
if (wants('test') && there('soda-test.parquet')) await talk('soda-test.parquet', 'talk-test.txt');
if (wants('stories') && there('stories-0.parquet', 'stories-1.parquet')) {
  await stories(['stories-0.parquet', 'stories-1.parquet'], 'stories.txt', 'stories-test.txt');
}
if (wants('fiction')) await fiction('fiction.txt', 'fiction-test.txt');
if (wants('talk') && there('soda.parquet')) await talk('soda.parquet', 'talk.txt');
