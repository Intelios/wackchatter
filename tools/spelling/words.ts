/**
 * Reads the English Speller Database into one word to a line, for `examples/pack.rs`:
 *
 *     word ⇥ size ⇥ level ⇥ marks ⇥ British twin
 *
 * The size says how far down the list of common words it is, from 35 to 85, and the level how usual this spelling of
 * it is, where 0 is the usual one. The marks are `a` for one only Americans spell this way, `b` for one only the
 * British do, `n` for a name, `s` for a contraction, `x` for an abbreviation, and `!` for one nobody wants offered.
 * What such a line holds is explained in the README of https://github.com/en-wl/wordlist.
 */

import { join } from 'node:path';

const DATA = join(import.meta.dir, '../../data/spelling');
const LEVELS = '.=?v~V@-x';

type Word = { size: number; american: number; british: number; marks: Set<string>; twin?: string };
const words = new Map<string, Word>();

/** The usual one of every level there is, as spelled by whom. Nothing said about it means everybody. */
type Spelled = { american: number; british: number };
const EVERYBODY: Spelled = { american: 0, british: 0 };
const NOBODY = 99;

function spelled(info: string): Spelled {
  const by: Spelled = { american: NOBODY, british: NOBODY };
  let any = NOBODY;
  for (const part of info.split(' ')) {
    const found = /^([ABZCD_]?)([.=?v~V@\-x]?)$/.exec(part);
    if (!found) continue;
    const level = found[2] ? LEVELS.indexOf(found[2]) + 1 : 0;
    if (found[1] === 'A') by.american = Math.min(by.american, level);
    if (found[1] === 'B' || found[1] === 'Z') by.british = Math.min(by.british, level);
    if (found[1] === '_' || found[1] === '') any = Math.min(any, level);
  }
  return any < NOBODY ? { american: any, british: any } : by;
}

function add(word: string, size: number, by: Spelled, marks: string[]) {
  const there = words.get(word) ?? { size: 99, american: NOBODY, british: NOBODY, marks: new Set<string>() };
  // What an uncommon spelling has to say about its size is about the word, and not about this spelling.
  if (Math.min(by.american, by.british) <= 6) there.size = Math.min(there.size, size);
  there.american = Math.min(there.american, by.american);
  there.british = Math.min(there.british, by.british);
  for (const mark of marks) there.marks.add(mark);
  words.set(word, there);
}

type Line = { info: string; pos: string; by: Spelled; forms: { word: string; by: Spelled }[][] };

function read(line: string): Line | undefined {
  const parts = line.replace(/ #[!:]? .*$/, '').split(': ');
  const info = parts.shift()!;
  let by = EVERYBODY;
  if (parts.length > 1 && /^(\+|([ABZCD_]?[.=?v~V@\-x]?)( [ABZCD_]?[.=?v~V@\-x]?)*( \{\d+\})?)$/.test(parts[0]!) && parts[0] !== '-') {
    by = spelled(parts.shift()!.replace(/ \{\d+\}$/, ''));
  }
  const head = /^([!@-]?)(.*?)([*\-@~!†]?)(?: <([^>]*)>)?((?: \{[^}]*\})?)((?: \([^)]*\))?)$/.exec(parts.shift() ?? '');
  if (!head) return undefined;
  const word = head[2]!;
  const rest = parts.join(': ');
  const forms: Line['forms'] = [word === '' || word === '-' ? [] : [{ word, by }]];
  for (const entry of rest ? splitTop(rest) : []) {
    const all = entry.startsWith('(') ? entry.slice(1, -1).split(' | ') : [entry];
    forms.push(
      all.flatMap((one) => {
        const at = one.indexOf(': ');
        const spelling = at < 0 ? by : spelled(one.slice(0, at));
        const form = (at < 0 ? one : one.slice(at + 2)).replace(/[*\-@~!†]$/, '');
        return form === '' ? [] : [{ word: form, by: spelling }];
      }),
    );
  }
  return { info: `${info}${head[6]}`, pos: head[4] ?? '', by, forms };
}

/** At the commas that aren't inside of brackets. */
function splitTop(text: string): string[] {
  const all: string[] = [];
  let [depth, start] = [0, 0];
  for (let n = 0; n < text.length; n++) {
    if (text[n] === '(') depth++;
    else if (text[n] === ')') depth--;
    else if (text[n] === ',' && depth === 0) {
      all.push(text.slice(start, n));
      start = n + 2;
    }
  }
  return [...all, text.slice(start)];
}

const text = await Bun.file(join(DATA, 'from/esdb.txt')).text();
for (const group of text.split('\n\n')) {
  const lines = group.split('\n').filter((line) => /^\d/.test(line)).flatMap((line) => read(line) ?? []);
  for (const line of lines) {
    const size = Number.parseInt(line.info, 10);
    const [pos, kind = ''] = line.pos.split('/');
    const marks: string[] = [];
    if (/\(offensive/.test(line.info)) marks.push('!');
    if (pos === 'abbr' || kind.startsWith('abbr')) marks.push('x');
    if (pos === 's') marks.push('s');
    if (pos === 'x' || pos === 'pre' || pos === 'suf' || pos === 'wp' || pos === 'we') marks.push('x');
    if (['person', 'surname', 'place', 'name', 'name?', 'upper', 'upper?', 'demonym', 'trademark'].includes(kind)) marks.push('n');
    for (const [n, forms] of line.forms.entries()) {
      // Whose something is, is a matter of rule and not of lists.
      for (const { word, by } of forms) if (n === 0 || !/'s?$/.test(word)) add(word, size, by, marks);
    }
  }
  // Two lines that say the same of two spellings stand after each other.
  for (const [n, one] of lines.entries()) {
    if (one.by.american > 3 || one.by.british <= 3) continue;
    const other = lines.slice(n + 1).concat(lines.slice(0, n)).find((two) => {
      return two.info === one.info && two.pos === one.pos && two.by.british <= 3 && two.forms.length === one.forms.length;
    });
    for (const [n, forms] of (other ? one.forms : []).entries()) {
      const [from, to] = [forms[0]?.word, other!.forms[n]?.[0]?.word];
      const there = from ? words.get(from) : undefined;
      if (there && to && from !== to) there.twin = to;
    }
  }
}

const out: string[] = [];
let twins = 0;
for (const [word, { size, american, british, marks, twin }] of [...words].sort(([a], [b]) => (a < b ? -1 : 1))) {
  // Open compounds are words of their own to whoever writes them.
  if (word.includes(' ') || !/^[\p{Script=Latin}'’.-]+$/u.test(word)) continue;
  if (american <= 3 && british > 3) marks.add('a');
  if (british <= 3 && american > 3) marks.add('b');
  const usual = Math.min(american, british);
  if (usual >= 7) continue;
  const other = marks.has('a') && twin && (words.get(twin)?.british ?? NOBODY) <= 3 ? twin : '';
  if (other) twins++;
  out.push([word, size, usual, [...marks].sort().join(''), other].join('\t'));
}
await Bun.write(join(DATA, 'words.tsv'), out.join('\n') + '\n');
console.log(`${out.length} words, ${twins} of them American with a British twin`);
