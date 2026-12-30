// The same tests as `cargo run --release -p wackspell --example score`, for the Mac's own checker:
//
//     cargo run --release -p wackspell --example score -- sets
//     osascript -l JavaScript tools/spelling/mac.js [name…]
//
// `cargo run --release -p wackchatter-engine --example slips` gives it a file of its own to go by.

ObjC.import('AppKit');

const checker = $.NSSpellChecker.sharedSpellChecker;
const tag = $.NSSpellChecker.uniqueSpellDocumentTag;
const LANGUAGE = 'en_GB';

const read = (path) => ObjC.unwrap($.NSString.stringWithContentsOfFileEncodingError(path, $.NSUTF8StringEncoding, null));

function guesses(text, at, length) {
  const range = $.NSMakeRange(at, length);
  const found = checker.guessesForWordRangeInStringLanguageInSpellDocumentWithTag(range, $(text), $(LANGUAGE), tag);
  return found.isNil() ? [] : ObjC.deepUnwrap(found);
}

/** Every place it marks: where, and how long. */
function marks(text) {
  const [all, string] = [[], $(text)];
  for (let from = 0; from < text.length; ) {
    const found = checker.checkSpellingOfStringStartingAtLanguageWrapInSpellDocumentWithTagWordCount(string, from, $(LANGUAGE), false, tag, null);
    if (Number(found.length) === 0) break;
    all.push([Number(found.location), Number(found.length)]);
    from = Number(found.location) + Number(found.length);
  }
  return all;
}

const percent = (part, all) => `${((100 * part) / Math.max(all, 1)).toFixed(1)}%`.padStart(8);

function run(args) {
  const folder = ObjC.unwrap($.NSFileManager.defaultManager.currentDirectoryPath);
  const file = args[0]?.endsWith('.json') ? args.shift() : `${folder}/data/spelling/sets.json`;
  const { sets = {}, hurried = [], sentences = [], places = [], right = [], texts = {}, twins = {} } = JSON.parse(read(file));
  const wants = (name) => args.length === 0 || args.includes(name);
  const plain = (word) => {
    const small = word.toLowerCase();
    return (twins[small] ?? small).replaceAll('isation', 'ization').replaceAll('ise', 'ize').replaceAll('ising', 'izing');
  };
  const same = (one, other) => one.toLowerCase() === other.toLowerCase() || plain(one) === plain(other);
  const out = [`${''.padEnd(10)} ${'words'.padStart(6)} ${'marked'.padStart(8)} ${'first'.padStart(8)} ${'top 3'.padStart(8)} ${'any'.padStart(8)}   time`];
  const line = (name, cases) => {
    let [all, marked, first, three, any] = [0, 0, 0, 0, 0];
    const times = [];
    for (const [text, at, length, meant, count] of cases) {
      all += count;
      if (marks(text).some(([from]) => from === at)) marked += count;
      const start = $.CFAbsoluteTimeGetCurrent();
      const found = guesses(text, at, length);
      times.push(($.CFAbsoluteTimeGetCurrent() - start) * 1000);
      const place = found.findIndex((guess) => same(guess, meant));
      if (place === 0) first += count;
      if (place >= 0 && place < 3) three += count;
      if (place >= 0) any += count;
    }
    times.sort((a, b) => a - b);
    const time = (share) => times[Math.floor((times.length - 1) * share)].toFixed(2);
    out.push(`${name.padEnd(10)} ${String(all).padStart(6)} ${percent(marked, all)} ${percent(first, all)} ${percent(three, all)} ${percent(any, all)}   ${time(0.5)} ms, 95 of 100 within ${time(0.95)}, longest ${time(1)}`);
  };
  for (const [name, cases] of Object.entries(sets)) {
    if (wants(name)) line(name, cases.map(([typed, meant, count]) => [typed, 0, typed.length, meant, count]));
  }
  if (wants('hurried')) line('hurried', hurried);
  if (wants('sentences')) line('sentences', sentences);
  if (wants('places')) {
    line('places', places);
    const falsely = right.reduce((sum, text) => sum + marks(text).length, 0);
    out.push(`${'right'.padEnd(10)} ${String(right.join(' ').split(/\s+/).length).padStart(6)} words, ${falsely} marked`);
  }
  for (const [name, lines] of Object.entries(texts)) {
    if (!wants(name)) continue;
    let [words, marked] = [0, 0];
    const start = $.CFAbsoluteTimeGetCurrent();
    for (const text of lines) {
      words += text.split(/\s+/).filter(Boolean).length;
      marked += marks(text).length;
    }
    const took = ($.CFAbsoluteTimeGetCurrent() - start) * 1000;
    out.push(`${name.padEnd(10)} ${String(words).padStart(6)} words with nothing wrong: ${marked} marked (${((1000 * marked) / words).toFixed(2)} in 1,000), in ${took.toFixed(0)} ms`);
  }
  return out.join('\n');
}
