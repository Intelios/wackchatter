/**
 * Asks 3.3's own code what the right answers are, and writes them down for the Rust tests.
 *
 *     bun tools/answers/run.ts ../WackChatter-3
 *
 * Every question here is made up. The answers go into the tests of the crate that has the port of
 * what is asked, which are given the same questions.
 *
 * Those are enough to notice a change. For the thousands that find the rare case, ask other
 * questions, more of them, and keep the answers out of the repository:
 *
 *     SEED=2 TIMES=20 ANSWERS=/tmp/answers bun tools/answers/run.ts ../WackChatter-3
 *     ANSWERS=/tmp/answers cargo test -p wackchatter-story --test answers
 */

import { join, resolve } from 'node:path';

const [old] = process.argv.slice(2);
if (!old) throw new Error('Say where 3.3 is checked out.');
const from = (path: string) => import(join(resolve(old), path));
const crates = join(import.meta.dir, '../../crates');
const { SEED = '', TIMES = '1', ANSWERS } = process.env;

/** The same numbers every time, for each file on its own: adding a question to one leaves the rest. */
let state = 0;
const random = () => {
  state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
  return state / 2 ** 32;
};
const pick = <T>(list: readonly T[]): T => list[Math.floor(random() * list.length)]!;
/** Not by sorting with `random`: how often a sort compares is up to the engine's version. */
const shuffled = <T>(list: readonly T[]): T[] =>
  list.map((item) => ({ item, at: random() })).sort((a, b) => a.at - b.at).map(({ item }) => item);
/** How many questions to ask: more than usual when somebody wants more. */
const cases = (count: number) => count * Number(TIMES);
const many = <T>(count: number, make: (i: number) => T): T[] => Array.from({ length: count }, (_, i) => make(i));

/** Some of these fields, each with this chance. */
const some = (chance: number, fields: Record<string, () => unknown>) =>
  Object.fromEntries(Object.entries(fields).filter(() => random() < chance).map(([key, value]) => [key, value()]));

async function save(name: string, ask: () => unknown[], crate = 'story') {
  state = [...(name + SEED)].reduce((seed, letter) => Math.imul(seed, 31) + letter.charCodeAt(0), 0x2f6e2b1) >>> 0;
  const answers = ask();
  const folder = ANSWERS ?? join(crates, crate, 'tests/answers');
  await Bun.write(join(folder, `${name}.json`), `[\n${answers.map((a) => JSON.stringify(a)).join(',\n')}\n]\n`);
  console.log(`${name}: ${answers.length}`);
}

// --- Speech ---

const { dialogueRanges } = await from('src/features/chat/dialogue.ts');
const SCRAPS = ['"', '“', '”', '"', ' said ', 'no', '\n', '…', "don't", '😶‍🌫️', ' ', '\r\n', 'ü', '—', "'"];
await save(
  'speech',
  () => many(cases(300), () => {
    const text = many(2 + Math.floor(random() * 14), () => pick(SCRAPS)).join('');
    const speech = dialogueRanges(text).map((r: { start: number; end: number }) => text.slice(r.start, r.end));
    return { text, speech };
  }),
);

// --- Colours ---

const color = await from('shared/colors/color.ts');
const hex = () => `#${many(6, () => Math.floor(random() * 16).toString(16)).join('')}`;
await save(
  'colors',
  () => many(cases(120), (i) => {
    const colors = many(1 + (i % 3), hex);
    const { l, c, h } = color.hexToOklch(colors[0]);
    return {
      colors,
      oklch: [l, c, h],
      contrast: color.minimumGradientContrast(colors),
      readable: color.readablePalette(colors),
      // Often more colourful than a screen can show.
      vivid: color.oklchToHex({ l: 0.2 + random() * 0.7, c: 0.05 + random() * 0.3, h: i * 3 }),
    };
  }),
);

// --- Portraits ---

const { selectAvatarPalette } = await from('src/features/chat/portraitPalette.ts');
await save(
  'palettes',
  () => many(cases(12), (i) => {
    const [width, height] = [24 + (i % 4) * 5, 36 - (i % 3) * 7];
    const blobs = many(5, () => ({
      x: random(),
      y: random(),
      size: 0.08 + random() * 0.4,
      rgb: many(3, () => Math.floor(random() * 256)),
    }));
    const pixels = new Uint8ClampedArray(width * height * 4);
    for (let p = 0; p < width * height; p++) {
      const [x, y] = [(p % width) / width, Math.floor(p / width) / height];
      const blob = blobs.find((b) => Math.hypot(b.x - x, b.y - y) < b.size) ?? blobs[4]!;
      const grain = Math.floor(random() * 24) - 12;
      for (let c = 0; c < 3; c++) pixels[p * 4 + c] = blob.rgb[c]! + grain;
      pixels[p * 4 + 3] = i === 3 && p % 5 === 0 ? 20 : 255;
    }
    const palette = selectAvatarPalette(pixels, width, height);
    return { width, height, pixels: Buffer.from(pixels).toString('hex'), ...palette };
  }),
);

// --- Macros ---

const { createMacroRuntime, substituteMacros } = await from('shared/prompt/macros.ts');
const environment = {
  char: 'Mira Vale',
  user: 'Sam',
  description: 'Keeps the light.',
  personality: 'Dry.',
  scenario: 'An evening.',
  persona: 'Rows the post.',
  // No macros in it: 3.3 leaves those in a card's texts as they are, and 4.0 fills them in.
  mesExamples: '<START>\nMira Vale: Hm.',
  charVersion: '1.2',
  charPrompt: 'Be her.',
  charJailbreak: 'Still her.',
  creatorNotes: 'Notes.',
  model: 'some/model',
  lastMessage: 'last',
  lastUserMessage: 'yours',
  lastCharMessage: 'hers',
  maxContext: 32000,
  maxResponse: 900,
  extra: { original: 'ORIGINAL', Input: 'typed' },
};
const MACROS = [
  '{{char}}', '{{ USER }}', '<USER>', '<char>', '<CharIfNotGroup>', '<POV>', '{{persona}}', '{{description}}',
  '{{mesExamples}}', '{{maxPrompt}}', '{{maxcontext}}', '{{original}}', '{{input}}', '{{nope}}', '{{}}', '{{ }}',
  '{{// a note}}', '{{//}}', '{{trim}}', '{{TRIM}}', '{{newline}}', '{{noop}}', '{{{char}}}', '{{char}', '{char}}',
  '{{setvar::a::1}}', '{{setvar::a::two words}}', '{{setvar b  7.50 }}', '{{addvar::a::2}}', '{{addvar::b::-0.25}}',
  '{{addvar::a::}}', '{{setvar::list::["x"]}}', '{{addvar::list::3}}', '{{addvar::list::y}}', '{{getvar::a}}',
  '{{getvar::b}}', '{{getvar::list}}', '{{getvar::none}}', '{{incvar::a}}', '{{decvar::b}}', '{{hasvar::a}}',
  '{{deletevar::a}}', '{{varexists::list}}', '{{setglobalvar::g::0x10}}', '{{addglobalvar::g::1e3}}',
  '{{getglobalvar::g}}', '{{hasglobalvar::g}}', '{{flushglobalvar::g}}', '{{setvar::}}', '{{incvar}}',
  '{{pick::a::b::c}}', '{{pick:red, green ,blue}}', '{{pick::}}', '{{random::only}}', '{{reverse:abc def}}',
  '{{roll:nonsense}}', '{{lastMessage}}', '{{charJailbreak}}', '{{model::x}}', '{{getvar::a::b}}',
];
const FILLER = [' ', '\n\n', ' and ', '"', ', ', '  \n', 'ünïcode — ', '1', ''];
await save(
  'macros',
  () => many(cases(400), (i) => {
    const text = many(1 + Math.floor(random() * 9), () => pick(MACROS) + pick(FILLER)).join('');
    const runtime = createMacroRuntime({ b: 3, seed: '12' }, {});
    const seed = `chat-${i % 7}`;
    const answer = substituteMacros(text, environment, seed, { runtime, source: 'test' });
    return {
      text,
      seed,
      answer,
      local: runtime.local,
      global: runtime.global,
      changed: [runtime.localChanged, runtime.globalChanged],
      warnings: runtime.warnings.map((w: { macro: string }) => w.macro),
    };
  }),
);

// --- A card in a line ---

const { introLine } = await from('src/shell/intro.ts');
const SAID = [
  'Mira keeps the light.', 'Name: Mira', 'Age: 34 ', '[Mira= "dry"', ' Dry, exact and', 'Is she?', 'She rows out every evening and',
  '\n\n', 'A lighthouse keeper of the old kind! ', 'Traits: [calm', '{{char}} is ', '<b>', 'known for 3.5 things ', 'over the harbour',
  "Dr. O'Hara: ", '—', '“Quiet.” ', '\t',
];
await save(
  'intros',
  () => many(cases(300), () => {
    const description = many(Math.floor(random() * 12), () => pick(SAID)).join(pick(['', ' ']));
    return { description, intro: introLine(description) };
  }),
);

// --- A card to read ---

const { defaultSectionId, readCardSheet } = await from('src/features/chat/cardSheet.ts');
const { firstHitSection, searchCard } = await from('src/features/chat/cardSearch.ts');
const LINES = [
  '## Looks', '## **Past** ##', '# Mira', '### Hair ', '#keeper', '##', '## ##', '<looks>', '</looks>', '<past-life>', '</past-life>', '<hair>Long.</hair>',
  '<START>', '</b>', '[Looks]', '[ Her past ]', '[a b c d e f g]', '[]', '[Looks', 'Looks:', '**Looks:**', 'Physical Description:', 'Her past :', 'Past：', 'Name: Mira', 'Likes & Dislikes:',
  'She had one rule:', 'Mira made one promise:', 'lower case:', 'One, two:', 'Notes (old):', ':', '…:', 'Ämter:', 'ärger:', '«Body»:', 'Two words here and four:', "[Mira's body= \"grey\", \"tall\"]",
  '[Mira’s past life: "sea"]', '[Temper= dry]', '[=x]', '[Mind= ]', '[physical_features = "x" ]', 'Body("grey" + "tall")', "Mind ('dry')", "Mind-set('dry'),", '[character("Mira")', '{', '}]',
  '{{user}}: "Hm?"', '{{char}}: *She nods.*', 'Dark hair, grey eyes.', 'She keeps the light.', '  Set in.', '', '', '', '', ' ', '\t', 'The coast.\r', '\r', 'BODY:', '灯台守:', '1:', '1st form:',
];
await save(
  'readings',
  () => many(cases(500), (i) => {
    const text = (most: number) => many(Math.floor(random() * most), () => pick(LINES)).join('\n');
    const entry = () => some(0.7, {
      keys: () => many(Math.floor(random() * 3), () => pick(['lamp', ' scar ', '', 'the sea'])),
      comment: () => pick(['The dive', ' Lamp ', '', '  ']),
      content: () => pick(['Brass.', '\nDeep water.\n', '', 'Looks:\nx\n\nPast:\ny']),
    });
    const data = some(0.6, {
      description: () => text(14),
      personality: () => text(8),
      scenario: () => text(4),
      mes_example: () => text(4),
      character_book: () => ({ extensions: {}, entries: many(Math.floor(random() * 3), entry) }),
      updates: () => many(Math.floor(random() * 3), () => ({ ...some(0.7, { label: () => pick(['1.2', ' v1 ']) }), text: pick(['A lamp.', '\nMore.\n', ' ']) })),
    });
    const sheet = readCardSheet(data);
    const query = pick(['looks', 'MIRA', 'sea', 'ä', ' the ', 'x', '((', 'past']);
    const found = searchCard(sheet.sections, query);
    const open = pick(sheet.sections as { id: string }[]).id;
    const jump = firstHitSection(found, open);
    return {
      data,
      sections: sheet.sections.map((s: { id: string; label: string; text: string }) => [s.id, s.label, s.text]),
      first: defaultSectionId(sheet),
      query,
      open,
      counts: sheet.sections.map((s: { id: string }) => found.counts.get(s.id) ?? 0),
      labels: sheet.sections.map((s: { id: string }) => found.labelled.has(s.id)),
      jump,
    };
  }),
);

const { cardFolds, cardUpdates, greetingPreview, readableCardText, readableNotes } = await from('src/shell/sheet.ts');
const { readScenarioNotes } = await from('src/features/chat/creatorNotes.ts');
const NOTES = [
  'the form', '- a drawer', '* after hours', '3. the stove', '4) late', '(5) later', '6 - last', '7 — very last', 'Scenarios:', 'Openings ： ', 'Written late.', '', '', '', ' ', '-', '- ', '• one', '12.5 hours',
  '<b>loud</b>', '<div class="x">', '</div>', '<br>', '<BR />', '<li>one', '</li>', '<ul>', '</ul>', '<p>', '</P >', '<!-- a note -->', '<!--', '<style>.x { y: z }</style>', '<style>', '&amp;', '&#8220;x&#x201d;', '&nope;',
  '&#0;', '&#x110000;', '&NBSP;', 'a < b > c', '<3', '{{char}} and {{USER}}', '<USER> or <Char>', '{{random:a,b}}', '<h1>Mira</h1>', '<img src="x">', '</script>', 'It costs $1 & $&.',
];
await save(
  'notes',
  () => many(cases(500), (i) => {
    const notes = many(1 + Math.floor(random() * 9), () => pick(NOTES)).join(pick(['\n', '\n', '\r\n', '\n\n']));
    const greetings = many(Math.floor(random() * 4), () => pick([notes, ' ', 'One.\n\nTwo.', 'One\ntwo\n \n three\r\n\r\nfour']));
    const names = { char: 'Mira Vale', user: 'Sam' };
    const data = { first_mes: pick(['', 'Hm.']), scenario: pick([' ', notes]), alternate_greetings: greetings, updates: [{ label: ' 1.2 ', text: notes }] };
    const folds = cardFolds({ description: '', personality: '', mes_example: '', system_prompt: '', post_history_instructions: '', ...data });
    const count = 1 + (i % 5);
    const read = readScenarioNotes(notes, count);
    return {
      notes,
      data,
      folds: folds.map((f: { kind: string; label: string; text: string; greetings: string[] }) => [f.label, f.kind === 'text' ? [f.text] : f.greetings]),
      updates: cardUpdates(data, names).map((u: { label: string; text: string }) => [u.label, u.text]),
      words: readableNotes(readableCardText(notes, names)),
      glimpse: greetingPreview(notes),
      count,
      // It only looks at lines, so how those end is all the same.
      openings: [read.intro, read.scenarios, read.outro].map((part) => (typeof part === 'string' ? part.replace(/\r\n?/g, '\n') : part)),
    };
  }),
);

// --- Keys as they are typed ---

const { joinKeys, splitKeys } = await from('shared/worldinfo/keys.ts');
const TYPED = ['red', 'and/or', '/', '/', '\\', '\\/', ',', ',', ', ', ' ', '\u00a0', '/wyrm(s)?/i', '/red,blue/', 'ü', 'the sea'];
await save(
  'keys',
  () => many(cases(300), () => {
    const line = many(Math.floor(random() * 9), () => pick(TYPED)).join('');
    const keys = splitKeys(line);
    return { line, keys, joined: joinKeys(keys) };
  }),
);

// --- Memory ---

const coverage = await from('src/features/summary/coverage.ts');
const summing = await from('src/features/summary/request.ts');
const { memoryChanges, memoryCoverage, memorySections, sectionLines, withSection, inlineParts, changeKey } =
  await from('src/shell/memory.ts');
const { messageFingerprint } = await from('shared/nexus/state.ts');
const { buildRecapRequest } = await from('shared/chat/recap.ts');
/** Counts letters, so that how tokens are counted is no part of the question. */
const letters = {
  countText: (text: string) => text.length,
  countChat: (messages: { content: string }[]) => messages.reduce((sum, message) => sum + message.content.length + 4, 3),
};
const REMARKS = ['The lamp is lit.', 'Nobody', ' answers. ', '\n', '**Wet** through', '<status>calm</status>', ' ', '“No.”', '{{char}}', '🐉', 'é'];
const chatter = (count: number) => many(count, (i) => {
  const hidden = random() < 0.25;
  const yours = random() < 0.5;
  return {
    id: `m${i}`,
    name: pick(['Mira Vale', 'Wren', '', ' ']),
    is_user: yours,
    is_system: hidden,
    ...(hidden && random() < 0.6 ? { hiddenBy: 'summary' } : {}),
    ...(yours ? { persona_id: pick([null, 'wren', undefined]) } : {}),
    mes: random() < 0.1 ? '  ' : many(1 + Math.floor(random() * 4), () => pick(REMARKS)).join(''),
  };
});
await save('coverage', () => many(cases(200), () => {
  const messages = chatter(1 + Math.floor(random() * 10));
  const usable = coverage.summarisable(messages);
  const prints = usable.map(messageFingerprint);
  const held = prints.filter(() => random() < 0.6);
  const version = () => ({
    text: pick(['It began.', '', ' ', 'Later']),
    ...(random() < 0.7 ? { covered: random() < 0.8 ? held : prints } : {}),
    ...(random() < 0.4 ? { checkpointMessageId: pick(messages).id } : {}),
    ...(random() < 0.8 ? { updatedAt: '2026-12-24T10:00:00.000Z' } : {}),
  });
  const history = many(Math.floor(random() * 7), version);
  const summary = random() < 0.1 ? undefined : { ...version(), ...(history.length ? { history } : {}) };
  const { runs, inMemory, changed, fresh, hidden, cut } = memoryCoverage(messages, summary);
  const keep = Math.floor(random() * 4);
  return {
    messages, summary: summary ?? null, prints,
    runs: runs.map((run) => [run.state, run.length]), inMemory, changed, fresh, hidden, cut,
    holds: coverage.summaryCoverage(usable, summary).fingerprints,
    kept: coverage.withHistory(summary) ?? null,
    undone: coverage.undoneSummary(summary),
    restored: coverage.restoredSummary(summary, 1),
    keep, hides: coverage.messagesToHide(messages, held, keep), some: held,
  };
}));
await save('summaries', () => many(cases(120), (i) => {
  const messages = coverage.summarisable(chatter(1 + Math.floor(random() * 8)));
  const card = {
    name: pick(['Mira Vale', 'Dr. Reed']),
    description: pick(['', ' ', '{{char}} keeps a lamp for {{User}}.', 'Tall.']),
    scenario: pick(['', 'A lighthouse.', ' ', '{{user}} is late']),
  };
  const persona = pick([null, { name: 'Wren', description: 'A courier. {{CHAR}} knows {{user}}.' }, { name: '', description: '' }]);
  const cast = summing.summaryCast(card, persona, 'User');
  const prompt = pick(['Keep it under {{words}} words, {{words}}!', 'About {{char}} and {{user}}. {{x}}']);
  const words = 25 * (1 + (i % 30));
  const scripts = random() < 0.5 ? [] : [{
    id: 's', scriptName: 's', findRegex: '/<status>.*?<\\/status>|Nobody/g', replaceString: '', trimStrings: [], placement: pick([[1], [2], [1, 2]]),
    disabled: random() < 0.1, markdownOnly: false, promptOnly: random() < 0.9, runOnEdit: true, substituteRegex: 0, minDepth: pick([null, 1]), maxDepth: pick([null, 2]),
  }];
  const memory = pick(['', ' ', 'So far.\n']);
  const instructions = summing.summaryInstructions(prompt, words, cast);
  const entries = summing.transcriptLines(messages, scripts);
  const lines = entries.map((entry: { line: string }) => entry.line);
  const build = (some: string[]) => summing.summaryMessages({ instructions, cast, memory, lines: some });
  const budget = Math.floor(letters.countChat(build([])) + random() * 200 - 20);
  return {
    messages, card, persona, prompt, words, scripts, memory, budget,
    sent: build(lines).map((message: { role: string; content: string }) => [message.role, message.content]),
    which: entries.map((entry: { message: { id: string } }) => messages.findIndex((one: { id: string }) => one.id === entry.message.id)),
    fit: summing.linesThatFit({ lines, budget, counter: letters, build }),
  };
}));
const RECALLED = ['## Who is who\n', '## Facts\n', '##Facts\n', '### Small\n', '- Mira keeps the lamp\n', '- Mira keeps the **old** lamp lit\n', '* one\n', '1. first\n', '2) second\n', '\n', 'Plain *words* here.\n', '**a** and *b c* and * d *', '***both***\n', 'It’s Wren’s job\n', '•  dot\n', '-none\n', '  - in\n'];
await save('recollections', () => many(cases(200), () => {
  const text = () => many(Math.floor(random() * 9), () => pick(RECALLED)).join('');
  const [now, before] = [text(), text()];
  const sections = memorySections(now);
  const changes = memoryChanges(now, before);
  const at = Math.floor(random() * 3);
  return {
    now, before, at,
    sections: sections.map((section: { title: string | null; body: string }) => [
      section.title, section.body,
      sectionLines(section.body).map((line: { kind: string; text: string }) => [
        line.kind === 'item', line.text, changes.get(changeKey(section.title, line.text)) ?? null,
        inlineParts(line.text).filter((part: { text: string }) => part.text).map((part: { text: string; strong?: boolean; em?: boolean }) => [part.text, part.strong ? 'strong' : part.em ? 'em' : '']),
      ]),
    ]),
    edited: withSection(now, at, ' other\n'),
  };
}));
await save('recaps', () => many(cases(80), () => {
  const messages = chatter(Math.floor(random() * 12));
  const maxContext = 1100 + Math.floor(random() * 260);
  const { messages: sent, total, dropped, fits } = buildRecapRequest({ messages, counter: letters, maxContext, maxTokens: 0 });
  return { messages, room: maxContext, sent: sent.map((message: { role: string; content: string }) => [message.role, message.content]), total, dropped, fits };
}));

// --- Names in order ---

const SYLLABLES = [
  'a', 'A', 'b', 'e', 'E', 'é', 'É', 'è', 'ê', 'o', 'ö', 'Ö', 'ø', 'ñ', 'n', 'ß', 's', 'ss', 'æ', 'Æ', 'ł', 'ç', 'z', 'Z', 'я', 'Я', 'あ', '漢', 'Mira', 'mira', 'Vale',
  ' ', ' ', '-', '—', '_', '.', ',', "'", '’', '"', '(', ')', '[', '&', '!', '?', '/', '#', '+', '$', '€', '★', '♥', '🐉', '1', '2', '10', '9',
];
await save('names', () =>
  many(cases(500), () => {
    const name = () => many(1 + Math.floor(random() * 4), () => pick(SYLLABLES)).join('');
    const [a, b] = [name(), name()];
    // As often as not, two that are nearly the same.
    const other = random() < 0.5 ? b : random() < 0.5 ? a.toUpperCase() : a.normalize('NFD').replace(/\p{M}/gu, '') + pick(['', '', ' ', 'a']);
    return { a, b: other, order: Math.sign(a.localeCompare(other)) };
  }),
);

// --- Markdown ---

const { default: ReactMarkdown } = await from('node_modules/react-markdown/index.js');
const { default: remarkBreaks } = await from('node_modules/remark-breaks/index.js');
const { default: remarkGfm } = await from('node_modules/remark-gfm/index.js');
const { rehypeDialogue } = await from('src/features/chat/dialogue.ts');

type Look = { ink: string; strong: boolean; slanted: boolean; struck: boolean; code: boolean; url: string };
type Letter = { text: string; look: Look };
type Element = { type: unknown; props: Record<string, any> };
const PLAIN: Look = { ink: '', strong: false, slanted: false, struck: false, code: false, url: '' };
const INLINE = new Set(['em', 'strong', 'a', 'del', 'code', 'span', 'br', 'img', 'input']);
const childrenOf = (node: Element): unknown[] => [node.props.children ?? []].flat(9);
const isElement = (node: unknown): node is Element => typeof node === 'object' && node !== null && 'props' in node;

/** What a browser shows of some text: spaces in a row are one, and a line neither starts nor ends in one. */
function shown(nodes: unknown[]): unknown[] {
  const letters: Letter[] = [];
  const walk = (node: unknown, look: Look) => {
    if (typeof node === 'string') {
      for (const text of node) letters.push({ text, look });
    } else if (isElement(node)) {
      const inside = { ...look };
      if (node.type === 'br') return void letters.push({ text: '\n', look: { ...PLAIN, ink: 'break' } });
      // The port hasn't got pictures yet, and shows what they are called.
      if (node.type === 'img') return walk(node.props.alt, { ...look, ink: 'Link', url: node.props.src });
      if (node.type === 'em') Object.assign(inside, { slanted: true, ink: 'Emphasis' });
      if (node.type === 'strong') Object.assign(inside, { strong: true, ink: 'Strong' });
      if (node.type === 'del') inside.struck = true;
      if (node.type === 'a') Object.assign(inside, { ink: 'Link', url: node.props.href });
      if (node.type === 'code') Object.assign(inside, { code: true, ink: 'Code' });
      if (node.type === 'span') inside.ink = 'Speech';
      for (const child of childrenOf(node)) walk(child, inside);
    }
  };
  for (const node of nodes) walk(node, PLAIN);
  const out: Letter[] = [];
  const space = (letter?: Letter) => letter?.text === ' ' && !letter.look.code;
  for (const letter of letters) {
    const last = out.at(-1);
    if (letter.look.ink === 'break') {
      if (space(last)) out.pop();
      out.push({ text: '\n', look: PLAIN });
    } else if (!letter.look.code && /[ \t\n\r\f]/.test(letter.text)) {
      if (last && last.text !== '\n' && !space(last)) out.push({ text: ' ', look: letter.look });
    } else out.push(letter);
  }
  if (space(out.at(-1))) out.pop();
  const runs: { text: string; look: Look }[] = [];
  for (const { text, look } of out) {
    const last = runs.at(-1);
    if (last && JSON.stringify(last.look) === JSON.stringify(look)) last.text += text;
    else runs.push({ text, look });
  }
  return runs.map(({ text, look }) => {
    const flags = ['strong', 'slanted', 'struck', 'code'].filter((flag) => look[flag as keyof Look]);
    return [text, [look.ink, ...flags].join(' ').trim(), ...(look.url ? [look.url] : [])];
  });
}

type Hast = { type: string; tagName?: string; properties?: Record<string, unknown>; children?: Hast[] };

/**
 * 3.3 never looks for speech in a list whose items stand close together, though it does in every
 * other. The port does, so its answer is what 3.3 says when the items' words are a paragraph.
 */
function rehypeClose() {
  return (tree: Hast) => {
    const visit = (node: Hast) => {
      if (node.tagName === 'li') {
        const children: Hast[] = [];
        for (const child of node.children!) {
          const last = children.at(-1);
          if (child.type === 'element' && !INLINE.has(child.tagName!)) children.push(child);
          else if (last?.properties?.className === 'close') last.children!.push(child);
          else children.push({ type: 'element', tagName: 'p', properties: { className: 'close' }, children: [child] });
        }
        node.children = children;
      }
      node.children?.forEach(visit);
    };
    visit(tree);
  };
}

/** What 3.3 draws for a message, block by block. */
function blocks(nodes: unknown[]): unknown[] {
  const out: unknown[] = [];
  let line: unknown[] = [];
  const flush = () => {
    const words = shown(line);
    if (words.length) out.push(['line', words]);
    line = [];
  };
  for (const node of nodes) {
    if (!isElement(node) || INLINE.has(node.type as string)) {
      line.push(node);
      continue;
    }
    flush();
    const inside = childrenOf(node);
    const only = (type: string) => inside.filter((child): child is Element => isElement(child) && child.type === type);
    if (node.type === 'p') {
      // A box to tick sits in its item's first paragraph.
      const words = shown(inside.filter((child) => !(isElement(child) && child.type === 'input')));
      const close = node.props.className === 'close';
      if (!close || words.length) out.push([close ? 'line' : 'p', words]);
    } else if (/^h\d$/.test(node.type as string)) out.push(['h', Number((node.type as string)[1]), shown(inside)]);
    else if (node.type === 'pre') out.push(['code', childrenOf(inside[0] as Element).join('').replace(/\n$/, '')]);
    else if (node.type === 'blockquote') out.push(['quote', blocks(inside)]);
    else if (node.type === 'hr') out.push(['rule']);
    else if (node.type === 'ul' || node.type === 'ol') {
      const items = only('li').map((item) => {
        const box = JSON.stringify(item).match(/^.*?"type":"checkbox","checked":(true|false)/);
        const own = item.props.className === 'task-list-item' && box ? box[1] === 'true' : null;
        return [own, blocks(childrenOf(item))];
      });
      out.push(['list', node.type === 'ol' ? (node.props.start ?? 1) : null, items]);
    } else if (node.type === 'table') {
      const rows = [...only('thead'), ...only('tbody')].flatMap(childrenOf).filter(isElement);
      out.push(['table', rows.map((row) => childrenOf(row).filter(isElement).map((cell) => shown(childrenOf(cell))))]);
    } else throw new Error(`3.3 drew a ${String(node.type)}`);
  }
  flush();
  return out;
}

// 3.3 looks for addresses twice, and the second time also finds one that starts with www right after
// other punctuation. The port looks once, so none here does.
const PIECES = [
  '*She nods.*', '**Fine**', '***both***', '"No," he said', '“Quiet.”', '`x = "1"`', '~~gone~~', '~once~', '* not a list', '_so_ it goes',
  '<b>bold</b>', '<!-- note -->', '[here](https://a.b/c "t")', '[bad](javascript:x)', 'https://d.e/f?g=h&i.', ' www.j.k ', 'me@l.m', '&amp;', '\\*kept\\*',
  'a  b', '5 * 3 * 2', '**"Loud,"** she said', '*thinks "why"*', '"half *open"* here"', 'don\'t', '…', '—', '灯台守', '[^1]', '![map](https://n.o/p.png)', '$5 and $6',
];
const STARTS = [
  '', '', '', '', '', '# ', '### ', '###### ', '> ', '> > ', '- ', '- ', '* ', '1. ', '7) ', '  - ', '    ', '- [x] ', '- [ ] ', '\t', '   1. ', '> - ',
];
const WHOLE = [
  '---', '***', '```', '```rust', '~~~', '| a | "b" |\n| - | :-: |\n| 1 | *2* |', '| x |\n| - |', '===', '<div>', '</div>', '| 1 |', '<!--', '-->',
];
await save(
  'markdown',
  () => many(cases(600), () => {
    const line = () => pick(STARTS) + many(1 + Math.floor(random() * 3), () => pick(PIECES)).join(pick([' ', ' ', '', '  ']));
    const message = () =>
      many(1 + Math.floor(random() * 7), () => (random() < 0.15 ? pick(WHOLE) : line()) + pick(['\n', '\n', '\n\n', '\n\n', '  \n', '\r\n']))
        // 3.3 misses a list that starts past 1 when indented code comes right before it.
        .map((part, i, all) => (/^( {4}|\t)/.test(all[i - 1] ?? '') ? part.replace('7) ', '1) ') : part))
        .join('');
    let text = message();
    // Where these touch, 3.3's parser and the port's read them differently, and neither is wrong.
    while (/~[*_]|[*_]~|\*{4}|&i\.\[/.test(text)) text = message();
    const drawn = ReactMarkdown({ children: text, remarkPlugins: [remarkGfm, remarkBreaks], rehypePlugins: [rehypeClose, rehypeDialogue] });
    // How a line ends inside code shows nowhere.
    const answer = JSON.stringify(blocks(childrenOf(drawn))).replaceAll('\\r\\n', '\\n');
    return { text, blocks: JSON.parse(answer) };
  }),
);

// --- Regex scripts ---

const regex = await from('shared/regex/engine.ts');
const FINDS = [
  'cat', '/cat/g', '/c(a)t/gi', '/(?<who>[A-Z]\\w+):\\s?/g', '/<b>[\\s\\S]*?<\\/b>/g', '/\\*(.+?)\\*/g', '^\\s+|\\s+$',
  '/^\\s+|\\s+$/gm', '/"([^"]*)"/g', '/(?:)/g', '/x*/g', '/\\b/g', '/[^\\x00-\\x7F]+/g', '/(\\d+)-(\\d+)/', '/foo/G',
  '/foo/gg', '//', '/[unclosed/', '{{char}}', '/{{char}}|{{user}}/g', '/(?<!\\w)the(?!\\w)/gi', '/(a)|(b)/g', '/\\s?—\\s?/g',
  '/\\n{2,}/g', '/./gs', '/$/m', '/\\{\\{(\\w+)\\}\\}/g', '/(.)\\1/g', '/[\\w\\-]+/', '/\\p{L}+/gu', '/^.*$/gm', '/é/gi',
];
const REPLACES = [
  '', 'X', '[$1]', '$0!', '{{match}}{{match}}', '$2-$1', '$<who>', '$<nobody>', '$&$$', '{{char}}: $1', '$10', '$', '\n$1\n',
  '{{MATCH}}1', '{{getvar::x}}', '<$1>',
];
// No emoji: a browser matches half of one at a time, and the port deliberately doesn't.
const TEXTS = [
  'The cat sat. A CAT, another cat.', 'Mira: hello\nSam: "No," the man said. 10-20', '  spaced  \n\n\n  lines  ',
  '*She nods.* "Fine — really," she says. *Now.*', 'a<b>gone\nlines</b>b aabbcc', 'Mira Vale and Sam {{char}} foo /foo/G',
  'ünïcode — É é 灯台守 xx', '', 'the then THE other the',
];
await save(
  'regex',
  () => many(cases(600), (i) => {
    const script = {
      id: 's', scriptName: 's', findRegex: pick(FINDS), replaceString: pick(REPLACES),
      trimStrings: i % 4 ? [] : [pick(['a', '{{user}}', '"', ' '])], placement: [2], disabled: false,
      markdownOnly: true, promptOnly: false, runOnEdit: true, substituteRegex: i % 3, minDepth: null, maxDepth: null,
    };
    // 3.3 has a bug: ask for the capture two past the last one, and JavaScript hands over the whole
    // text, which 3.3 pastes in. The port gives nothing, as 3.3 means to.
    if (script.replaceString === '$2-$1' && !/\(\\d|\(b/.test(script.findRegex)) script.replaceString = '$1';
    const text = pick(TEXTS);
    const expand = (source: string, name: string, postProcess?: (value: string) => string) =>
      substituteMacros(source, environment, '', { runtime: createMacroRuntime({ x: 'a.b' }, {}), source: name, postProcess });
    const macros = {
      expand: (source: string, name: string) => expand(source, name),
      expandEscaped: (source: string, name: string) => expand(source, name, regex.sanitizeRegexMacro),
    };
    return { script, text, answer: regex.runRegexScript(script, text, { macros }) };
  }),
);

// --- Tokens ---

const { encodingForModel, loadCounter } = await from('src/lib/tokenizer.ts');
const TOKEN_SCRAPS = [
  'The', ' lamp', ' is', ' lit', '.', ',', ' ', '  ', '   ', '\n', '\n\n', ' \n ', '\r\n', '\t', '\t\t', ' \t', '"', '“',
  '”', '…', '—', '*', '**', '***', '---', '...', '!?', "'s", "'S", "'ll", "'LL", "'lL", "'re", "'RE", "'ve", "'Ve", "'d", "'m", "'t",
  "'x", "'l", "n't", "'ſ", '’s', 'HTTPServer', 'iPhone', 'McDonald', 'ABC', 'aBc', 'XMLHttp', 'Über', 'naïve', 'ŁÓDŹ',
  'łódź', 'Привет', 'МИР', ' мир', '你好', '世界', '，', '。', '「', '」', 'こんにちは', 'カタカナ', '안녕', ' 하세요', 'مرحبا', ' بك',
  'שלום', 'नमस्ते', 'สวัสดี', 'e\u0301', 'E\u0301', '\u0301', ' \u0301', '!\u0301', '!!\u0301', 'ǅ', 'ʰ', 'ª', '1', '12', '123', '1234', '12345678', '٣',
  '½', '²', 'Ⅳ', '3.14', '$5', '€', '😀', '👩‍👩‍👧‍👦', '🇬🇧', '👍🏽', '\u200b', '\u00a0', '\u3000', '\u2028', '\u0085', '\ufeff', '/', '//', '/\n', '\n/',
  '<START>', '{{char}}', '{"a":1}', '\\', '`', '```', '#', '# ', '- ', 'https://example.com/a?b=c', 'aaaaaaaaaaaaaaaaaaaa',
  'zzzzzzzz', 'supercalifragilisticexpialidocious', 'x', 'Q', '~', '|', '=====', '_____', '\u0000', '\u007f', '𝒳', '𝓪𝓫𝓬', 'ﬁ',
];
const encodings = { cl100k_base: await loadCounter('cl100k_base'), o200k_base: await loadCounter('o200k_base') };
const counts = (ask: (counter: typeof encodings.cl100k_base) => number) => [ask(encodings.cl100k_base), ask(encodings.o200k_base)];
await save('tokens', () => [
  ...many(cases(3000), (i) => {
    const text = many(1 + Math.floor(random() * (i % 10 === 0 ? 120 : 9)), () => pick(TOKEN_SCRAPS)).join('');
    return { text, counts: counts((counter) => counter.countText(text)) };
  }),
  // Letters from everywhere, one after another, so no two kinds never meet. Not the three that
  // became letters in Unicode 17, after OpenAI drew up its list.
  ...many(cases(600), () => {
    const BLOCKS = [0x20, 0x20, 0x20, 0xa0, 0x100, 0x180, 0x250, 0x300, 0x370, 0x400, 0x530, 0x5d0, 0x620, 0x900, 0xe00, 0x10a0, 0x1e00, 0x2000, 0x2070, 0x2150, 0x2600, 0x3040, 0x30a0, 0x4e00, 0xac00, 0xff01, 0x1f600];
    const letters = many(3 + Math.floor(random() * 30), () => pick(BLOCKS) + Math.floor(random() * 90)).filter((c) => c < 0x209d || c > 0x209f);
    const text = String.fromCodePoint(...letters);
    return { text, counts: counts((counter) => counter.countText(text)) };
  }),
  ...many(cases(60), () => {
    const messages = many(Math.floor(random() * 5), () => ({
      role: pick(['system', 'user', 'assistant']),
      content: many(Math.floor(random() * 6), () => pick(TOKEN_SCRAPS)).join(''),
      ...(random() < 0.3 ? { name: pick(['Mira', 'example_user', 'Sam_Vale']) } : {}),
    }));
    return { messages, counts: counts((counter) => counter.countChat(messages)) };
  }),
  ...['gpt-4o', 'openai/gpt-4o-mini', 'gpt-4', 'gpt-4.1-nano', 'gpt-4.5', 'openai/GPT-5.2', 'gpt-5/x', 'o1', 'o3-mini', 'o4.1', 'o1x', 'o0', 'o10', 'olmo', 'x/o9', 'claude', '', '/', 'a/b/o2-']
    .flatMap((model) => ['auto', 'o200k_base', 'cl100k_base', 'nonsense'].map((chosen) => ({ model, chosen, encoding: encodingForModel(model, chosen) }))),
]);

// --- Lorebooks ---

const { activateWorldInfo, worldInfoBudget } = await from('shared/worldinfo/activate.ts');
const books = await from('shared/worldinfo/convert.ts');
const HEARD = [
  'the lamp', 'Lamp', 'red dragon', 'bored dragonfly', 'a tide', 'TIDE', 'маяк', 'Маяки', 'café', 'caf', 'x_y', 'oil', 'the rope.',
  "keeper's", 'Ω', 'ΟΔΟΣ', 'STORM', 'storm-lantern', '42', '420', 'and/or', '\n', '\n\n', '*nods*', '"no"', 'İstanbul', 'a-a-a', 'o/l', '\u00a0',
];
const KEYS = [
  'lamp', 'LAMP', ' lamp ', 'red dragon', 'dragon', 'tide', 'маяк', 'café', 'caf', 'x', 'x_y', 'oil', 'rope', 'keeper', "keeper's", 'Ω', 'ω', 'οδος',
  'storm', 'storm-lantern', '42', 'and/or', 'a-a', 'İ', 'i̇stanbul', '', ' ', '.', 'Mira', 'Sam:', '/l[ai]mp/', '/LAMP/i', '/storm.lantern/', '/^\\x01the/', '/dragon$/m',
  '/dragon.*tide/s', '/a/b/', '/(/', '/tide/gi', '/o\\/l/', '/\\u{3a9}/u', '/oil/ii', '/oil/gg', '/x/q', '//', '/', '/\\bcaf\\b/', '/(?<=red )dragon/', '/[^\\x01]nods/',
];
const speak = (most: number) => many(1 + Math.floor(random() * most), () => pick(HEARD)).join(pick([' ', ' ', ', ']));
const bookEntry = (uid: number) => ({
  ...some(0.95, { uid: () => uid }),
  key: many(Math.floor(random() * 4), () => pick(KEYS)),
  content: random() < 0.05 ? pick(['', '  ']) : `${speak(4)} [${uid}]`,
  ...some(0.5, { comment: () => pick(['', 'About the lamp', ' ']), order: () => pick([100, 100, 90, 5, 250]), position: () => pick([0, 1, 1, 4, 4, 2, 3, 5, 6, 7, 9]), depth: () => pick([0, 1, 4]) }),
  ...some(0.25, {
    keysecondary: () => many(Math.floor(random() * 3), () => pick(KEYS)), selectiveLogic: () => pick([0, 1, 2, 3, 7]), selective: () => pick([true, false]),
    group: () => pick(['a', 'a, b', 'b', ' b ,c', 'a,a', '']), groupWeight: () => pick([100, 1, 0, -5, 30]), probability: () => pick([0, 50, 100, 30, 99.5]),
    role: () => pick([0, 1, 2]), scanDepth: () => pick([null, 0, 1, 5, 2.5]), caseSensitive: () => pick([null, true, false]), matchWholeWords: () => pick([null, true, false]),
  }),
  ...some(0.12, {
    constant: () => true, disable: () => true, vectorized: () => true, ignoreBudget: () => true, excludeRecursion: () => true, preventRecursion: () => true,
    delayUntilRecursion: () => pick([true, 1, 2, 0, false]), useProbability: () => false, groupOverride: () => true,
  }),
});
await save('lore', () => many(cases(500), (i) => {
  const raw = many(1 + Math.floor(random() * 3), () => ({ entries: Object.fromEntries(many(Math.floor(random() * 9), (uid) => [uid * (i % 5 === 0 ? 3 : 1), bookEntry(uid)])) }));
  const messages = many(Math.floor(random() * 7), (at) => ({
    id: `m${at}`, name: pick(['Mira', 'Sam']), is_user: random() < 0.5, is_system: random() < 0.1, mes: random() < 0.06 ? pick(['', ' \n']) : speak(6),
  }));
  const settings = {
    depth: pick([2, 2, 1, 4, 0, 50]), budget: pick([25, 25, 1, 100]), budgetCap: pick([0, 0, 0, 12, 40]), recursive: random() < 0.8, maxRecursionSteps: pick([3, 3, 1, 0, 10]),
    caseSensitive: random() < 0.2, matchWholeWords: random() < 0.8, minActivations: 0,
  };
  const context = pick([1000, 100, 60]);
  const names = random() < 0.2;
  const seed = `chat-${i}:m${i % 3}`;
  const sources = raw.map((book, at) => ({ kind: 'global', name: `book ${at}`, book: books.normalizeBook(book, `book ${at}`) }));
  const budget = worldInfoBudget(settings, context);
  const found = activateWorldInfo({ sources, messages, settings, budget, countTokens: encodings.cl100k_base.countText, includeNames: names, seed });
  const which = (entry: { sourceName: string; uid: number; label: string }) => [entry.sourceName, entry.uid, entry.label];
  return {
    raw, messages, settings, context, names, seed, budget,
    before: found.before, after: found.after, depth: found.depth, tokens: found.tokens, full: found.budgetExhausted,
    activated: found.activated
      .toSorted((a: any, b: any) => b.order - a.order || a.sourceIndex - b.sourceIndex || a.uid - b.uid)
      .map((e: any) => [...which(e), e.reason, e.matchedKey ?? null, e.matchedIn ? [e.matchedIn.back, e.matchedIn.name, e.matchedIn.isUser] : null, e.pass, e.tokens, e.foldedFrom ?? null]),
    skipped: found.skipped.map((e: any) => [...which(e), e.reason, e.tokens ?? null]),
  };
}));

/** The names a card has for things, filled in as carelessly as cards are. */
const cardEntry = (id: number) => {
  const odd = (make: () => unknown) => (random() < 0.1 ? pick([null, 'text', 5, true, [], {}]) : make());
  const field = (chance: number, fields: Record<string, () => unknown>) => some(chance, Object.fromEntries(Object.entries(fields).map(([key, make]) => [key, () => odd(make)])));
  return {
    ...some(0.8, { id: () => (random() < 0.2 ? 1 : id) }),
    ...field(0.9, { keys: () => many(Math.floor(random() * 3), () => pick(KEYS)), content: () => speak(4) }),
    ...field(0.5, {
      secondary_keys: () => [pick(KEYS), 7, null], comment: () => pick(['', 'About']), constant: () => true, selective: () => pick([true, false]), insertion_order: () => pick([1, 50.5, 100]),
      enabled: () => pick([true, false]), position: () => pick(['before_char', 'after_char', '']),
    }),
    ...some(0.3, { name: () => 'theirs', priority: () => 10, use_regex: () => false, vendor: () => ({ deep: [1] }) }),
    ...some(0.8, { extensions: () => field(0.35, {
      position: () => pick([0, 1, 4, 7, 8, 1.5]), exclude_recursion: () => true, prevent_recursion: () => true, delay_until_recursion: () => pick([true, 2, 'x']), display_index: () => pick([0, 3, 9]),
      probability: () => 40, useProbability: () => false, depth: () => 2, selectiveLogic: () => pick([1, 3, 9]), outlet_name: () => 'o', group: () => 'g', group_override: () => true, group_weight: () => 7,
      scan_depth: () => 3, case_sensitive: () => true, match_whole_words: () => false, use_group_scoring: () => true, automation_id: () => 'a', role: () => pick([1, 2, 3]), vectorized: () => true,
      sticky: () => 1, cooldown: () => 2, delay: () => 3, triggers: () => ['normal', 4], ignore_budget: () => true, character_filter: () => ({ names: ['x'] }),
    }) }),
  };
};
const theirBook = (entries: unknown) => ({
  ...some(0.5, { description: () => 'd', scan_depth: () => pick([2, null]), token_budget: () => 500, recursive_scanning: () => true, vendor: () => ({ a: 1 }), extensions: () => ({ theirs: 1 }) }),
  ...some(0.9, { name: () => pick(['Harbour', '']) }),
  entries,
});
await save('books', () => many(cases(300), (i) => {
  const count = Math.floor(random() * 5);
  if (i % 2) {
    const card = theirBook(many(count, cardEntry));
    const read = books.toWorldInfoBook(structuredClone(card));
    const { originalData: _, ...file } = books.normalizeBook(structuredClone(card), 'A file');
    return { card, next: books.nextUid(read), written: JSON.stringify(books.toCharacterBook(read, 'Mira')), file: JSON.stringify({ ...file, name: 'A file' }) };
  }
  const entries = Object.fromEntries(shuffled(many(count, (uid) => [pick([uid, uid * 2, `${uid}x`, 'none']), { ...bookEntry(uid), ...some(0.2, { theirs: () => ({ a: 1 }), extensions: () => ({ b: 2 }), addMemo: () => 'yes', sticky: () => 'no', triggers: () => ['a', 1], displayIndex: () => pick([0, 5]) }) }])));
  const raw = theirBook(entries);
  const read = books.normalizeBook(structuredClone(raw), 'Fallback');
  return { raw, next: books.nextUid(read), name: read.name, written: JSON.stringify(books.toCharacterBook(read, 'Mira')), file: JSON.stringify({ ...read, name: 'A file' }) };
}));

// --- Presets ---

const { normalizePreset } = await from('shared/prompt/preset-io.ts');
const { DEFAULT_PROMPTS } = await from('shared/prompt/defaults.ts');

await save(
  'presets',
  () => many(cases(300), () => {
    const own = many(Math.floor(random() * 4), (i) => ({ identifier: pick([`custom-${i}`, `c${i}`]), name: pick(['Style', '🖋️ Style', '']), role: 'system', content: 'Be brief.', odd: i }));
    const built = DEFAULT_PROMPTS.filter(() => random() < 0.8).map((prompt: object) => ({ ...prompt, ...some(0.2, { enabled: () => false, content: () => 'x' }) }));
    const prompts = shuffled([...built, ...own]);
    const entry = (identifier: string) => ({ identifier, enabled: pick([true, false]), ...some(0.1, { note: () => 'kept' }) });
    const order = prompts.filter(() => random() < 0.8).map((prompt) => entry(prompt.identifier));
    if (random() < 0.2) order.push(entry('gone'));
    const lists = pick([
      [{ character_id: 100001, order }], [{ character_id: 100000, order: [entry('main')] }, { character_id: 100001, order, own: 1 }],
      [{ character_id: '100001', order }], [{ character_id: 100000, order }], [],
    ]);
    const settings = some(0.3, {
      temperature: () => pick([0.7, 1, 2, null]), top_p: () => 0.92, openai_max_context: () => 32000, names_in_completion: () => pick([true, false]),
      names_behavior: () => 2, chat_completion_source: () => pick(['palm', 'openai']), custom_prompt_post_processing: () => pick(['claude', 'strict']),
      image_inlining: () => pick([true, false]), video_inlining: () => pick([true, false]), claude_use_sysprompt: () => pick([true, false]),
      openrouter_sort_models: () => 'pricing.prompt', openrouter_group_models: () => pick([true, false]), ai21_model: () => pick(['j2-ultra', 'jamba']),
      extensions: () => ({ theirs: { deep: [1, 2] } }), someones_own: () => 'kept', wi_format: () => '[{0}]',
    });
    const raw = random() < 0.2
      ? { ...settings, version: 1, type: 'full', data: some(0.8, { prompts: () => prompts, prompt_order: () => pick([order, lists]) }) }
      : { ...settings, ...some(0.9, { prompts: () => prompts, prompt_order: () => lists }) };
    return { raw, read: JSON.stringify(normalizePreset(structuredClone(raw))) };
  }),
);

// --- Prompts ---

const { assemblePrompt } = await from('shared/prompt/assemble.ts');
const WORDING = [
  'Keep the lamp lit.', 'Write as {{char}}.', '{{user}} rows.', 'The tide', '\n', '\n\n', ' ', '{{setvar::mood::calm}}', '{{setvar::mood::storm}}', '{{getvar::mood}}',
  '{{addvar::n::1}}', '{{getvar::n}}', '{{incvar::n}}', '{{setglobalvar::g::{{x}}', '{{setglobalvar::g::2}}', '{{getglobalvar::g}}', '{{pick::red::green::blue}}', '{{nope}}', '{{NOPE}}',
  '{{lastMessage}}', '{{lastUserMessage}}', '{{lastCharMessage}}', '{{persona}}', '{{scenario}}', '{{personality}}', '{{maxPrompt}}', '{{// a note}}', '{{trim}}', '<USER>', '<BOT>',
  '<rules>', '{{original}}', '{{input}}', '{{summary}}', '{{memories}}', '{{charPrompt}}', '灯台守', '😀', '*nods*', '"No," she said.', '{{noop}}',
];
// A macro that names one of a card's texts, where that text has macros of its own: 3.3 puts it in as
// it was written, and 4.0 fills it in like SillyTavern. So a prompt has either the one or the other.
const NAMING = ['{{persona}}', '{{scenario}}', '{{personality}}', '{{charPrompt}}'];
const WITHOUT_MACROS = WORDING.filter((words) => !/\{\{|<(USER|BOT)>/.test(words));
const UNNAMED = WORDING.filter((words) => !NAMING.includes(words));
let wording = WORDING;
const prose = (most: number, from = wording) => many(1 + Math.floor(random() * most), () => pick(from)).join(pick([' ', '', '\n']));
const sometimes = (chance: number, make: () => string) => (random() < chance ? make() : '');
const promptScript = (i: number) => ({
  id: `s${i}`, scriptName: 's', findRegex: pick(['/lamp/g', 'the', '/[aeiou]/gi', '/^.*tide.*$/gm', '/{{char}}/g', '/[\\s\\S]*rows[\\s\\S]*/', 'nods', '/(\\w+) lit/']),
  replaceString: pick(['', '', 'L', '**{{match}}**', '{{user}}$1', '{{setvar::mood::regex}}', '{{getvar::mood}}!']), trimStrings: pick([[], ['l'], ['{{char}}']]),
  placement: pick([[1], [2], [1, 2], [2], [6]]), disabled: random() < 0.1, markdownOnly: random() < 0.3, promptOnly: random() < 0.85, runOnEdit: true, substituteRegex: pick([0, 0, 1, 2]),
  minDepth: pick([null, null, 0, 1, -1]), maxDepth: pick([null, null, 0, 2, 5]),
});
await save('prompts', () => many(cases(250), (i) => {
  const kind = pick(['normal', 'normal', 'normal', 'swipe', 'regenerate', 'continue', 'continue', 'impersonate']);
  const prefill = random() < 0.4;
  const named = random() < 0.5;
  wording = named ? WORDING : UNNAMED;
  const written = named ? WITHOUT_MACROS : UNNAMED;
  // Words of the character's after a reply that is carried on: a mistake of 3.3's, tested on its own.
  const role = () => pick(kind === 'continue' && prefill ? ['system', 'user'] : ['system', 'user', 'assistant']);
  const extras = (id: string) => ({
    ...some(0.5, { role }),
    ...some(0.15, { injection_position: () => 1 }),
    ...some(0.3, { injection_depth: () => pick([0, 1, 2, 4, 50]), injection_order: () => pick([100, 99, 101, 5]), injection_position: () => pick([0, 0, 1]) }),
    ...some(0.1, { injection_trigger: () => pick([['normal'], ['continue', 'swipe'], ['impersonate'], [], ['quiet']]), forbid_overrides: () => true }),
    ...(id.startsWith('own') && random() < 0.1 ? { role: 'documentation' } : {}),
  });
  const built = DEFAULT_PROMPTS.map((prompt: any) => {
    const fixed = ['chatHistory', 'dialogueExamples'].includes(prompt.identifier);
    return { ...prompt, ...(prompt.marker ? {} : some(0.7, { content: () => prose(6) })), ...(fixed || random() < 0.6 ? {} : extras(prompt.identifier)) };
  });
  const own = many(Math.floor(random() * 4), (at) => ({ identifier: `own-${at}`, name: `Own ${at}`, content: sometimes(0.9, () => prose(8)), ...extras(`own-${at}`) }));
  const prompts = [...built, ...own];
  const order = (random() < 0.7 ? prompts : shuffled(prompts)).map((prompt: any) => ({
    identifier: prompt.identifier, enabled: ['chatHistory', 'main'].includes(prompt.identifier) ? random() < 0.95 : random() < 0.85,
  }));
  const character = {
    name: pick(['Mira', 'Mira Vale 灯']), description: sometimes(0.9, () => prose(8, written)),
    // A preset always names these two.
    personality: `Dry. ${prose(2, WITHOUT_MACROS)}`, scenario: `An evening. ${prose(2, WITHOUT_MACROS)}`,
    mes_example: sometimes(0.6, () => many(1 + Math.floor(random() * 6), () => pick([
      '<START>\n', '<start>', '{{char}}: Hm. {{getvar::mood}}\n', '{{user}}: Well?\n', '<USER>: Old.\n', '  {{CHAR}} : Spaced.\n', '\n\n{{char}}:\n', 'Nobody says this.\n', '{{char}}: Two\nlines {{user}}: here.\n', '<BOT>:{{noop}}\n',
    ])).join('')),
    system_prompt: sometimes(0.3, () => (named ? `Card: ${prose(3, WITHOUT_MACROS)}` : `Card: {{original}} ${prose(3)} {{original}}`)), post_history_instructions: sometimes(0.3, () => prose(5)),
    creator_notes: 'Notes.', character_version: '1',
  };
  const raw = {
    prompts, prompt_order: [{ character_id: 100001, order }], openai_max_context: pick([300, 600, 900, 1500, 100000, 100000]), openai_max_tokens: pick([10, 40, 300]), continue_prefill: prefill,
    ...some(0.3, {
      openai_max_tokens_unlimited: () => true, names_behavior: () => pick([-1, 0, 1, 2]), squash_system_messages: () => true, send_if_empty: () => pick(['', 'Go on.', '{{noop}}', '{{user}} waits.']),
      wi_format: () => pick(['{0}', '[Lore: {0}]', '{0} and {0}']), personality_format: () => '[{{char}} is {{personality}}]', scenario_format: () => '[{{scenario}}]',
      new_chat_prompt: () => pick(['', '[A new chat with {{user}}]']), new_example_chat_prompt: () => '[Example of {{char}}]', continue_nudge_prompt: () => pick(['', 'More of {{char}}.']),
      continue_postfix: () => pick(['', '\n', ' ']), impersonation_prompt: () => pick(['', '{{noop}}', 'Write as {{user}}. {{getvar::mood}}']),
    }),
  };
  const preset = normalizePreset(structuredClone(raw));
  const persona = random() < 0.2 ? null : {
    id: 'p', name: pick(['Sam', 'Sam', 'Łucja of the Long Pier, Keeper of the Lamp and of Everything Else Besides']), description: sometimes(0.85, () => prose(4, written)), ...some(0.5, { position: () => pick(['inPrompt', 'topAuthorNote', 'bottomAuthorNote', 'atDepth', 'none']), depth: () => pick([0, 1, 3]), role }),
  };
  const count = Math.floor(random() ** 2 * 24);
  const messages = many(count, (at) => ({
    id: `m${at}`, name: at % 2 ? persona?.name ?? 'You there!' : character.name, is_user: at % 2 === 1 ? random() < 0.95 : random() < 0.05, is_system: random() < 0.06,
    mes: random() < 0.05 ? pick(['', ' \n']) : prose(at % 7 === 3 ? 60 : 10),
  }));
  // Only a reply with something in it is ever carried on.
  if (kind === 'continue') messages.push({ id: 'last', name: character.name, is_user: false, is_system: false, mes: `The lamp ${prose(4)}` });
  const lore = { before: sometimes(0.4, () => prose(5)), after: sometimes(0.3, () => prose(5)), depth: random() < 0.3 ? many(3, () => ({ depth: pick([0, 1, 4]), order: pick([100, 100, 7]), role: role(), content: sometimes(0.9, () => prose(3)) })) : [] };
  const note = random() < 0.35 ? { text: sometimes(0.9, () => prose(4)), ...some(0.6, { interval: () => pick([1, 1, 2, 3, 0]), position: () => pick(['beforeScenario', 'afterScenario', 'atDepth']), depth: () => pick([0, 2, 4]), role }) } : undefined;
  const memoryMode = pick(['classic', 'classic', 'off', 'off']);
  const slot = some(0.6, { template: () => pick(['[{{summary}}{{memories}}]', '{{noop}}', 'Before: {{summary}} {{memories}} {{getvar::mood}}']), position: () => pick(['none', 'beforeMain', 'afterMain', 'atDepth']), depth: () => pick([0, 2, 5]), role });
  const memory = sometimes(0.5, () => ` ${prose(4)} `);
  const guides = random() < 0.3 ? many(2, (at) => ({ id: `g${at}`, name: 'Guide', text: sometimes(0.9, () => prose(3)), enabled: random() < 0.8 })) : [];
  const guidance = sometimes(0.25, () => prose(4));
  const guidanceSettings = some(0.4, { template: () => pick(['Now: {{input}}', '{{input}} {{input}}']), depth: () => pick([0, 1, 3]), role, guideDepth: () => pick([0, 1, 3]), guideRole: role });
  const scripts = random() < 0.35 ? many(1 + Math.floor(random() * 3), promptScript) : [];
  const variables = some(0.5, { n: () => 3, mood: () => 'fair' });
  const globals = some(0.5, { g: () => 'all' });
  const impersonation = kind === 'impersonate' ? (preset.impersonation_prompt ?? '') : '';
  const answer = assemblePrompt({
    preset, character: character as any, persona: persona as any, messages: messages as any, generationType: kind as any,
    worldInfoBefore: lore.before, worldInfoAfter: lore.after, worldInfoDepth: lore.depth as any, authorNote: note as any,
    summary: memoryMode === 'classic' && memory ? ({ text: memory } as any) : undefined, summarySettings: slot as any, memoryMode: memoryMode as any, memoryText: memory, memorySettings: slot as any,
    guides: guides as any, guidance, guidanceSettings: guidanceSettings as any, localVariables: variables as any, globalVariables: globals as any, countTokens: encodings.cl100k_base, seed: `chat-${i}`,
    regexScripts: scripts as any, finalControls: impersonation.trim() ? [{ identifier: 'impersonate', role: 'system', content: impersonation, macros: true }] : undefined,
  });
  return {
    seed: `chat-${i}`, kind, raw, character, persona, messages, lore, note, memoryMode, memory, slot, guides, guidance, guidanceSettings, scripts, variables, globals,
    ok: answer.ok, sent: answer.messages.map((m: any, at: number) => [m.role, m.content, m.name ?? null, answer.origins[at]]), counts: answer.tokenCounts, total: answer.totalTokens, dropped: answer.droppedMessages,
    warnings: answer.macroWarnings.map((w: any) => [w.macro, w.source]), local: answer.variableUpdates.localChanged ? answer.variableUpdates.local : null, global: answer.variableUpdates.globalChanged ? answer.variableUpdates.global : null,
  };
}));

// --- Requests ---

const { prepareChatRequest } = await from('src/features/chat/chatRequest.ts');
const { chatReducer, initialChatState } = await from('src/features/chat/state/chatReducer.ts');
const { createDefaultPreset } = await from('shared/prompt/defaults.ts');
const { updatePrompt } = await from('shared/prompt/preset-io.ts');
const { DEFAULT_NEXUS } = await from('shared/nexus/types.ts');
const { DEFAULT_AUTHOR_NOTE } = await from('shared/types/chat.ts');

const ROUTER = 'https://openrouter.ai/api/v1';
const MODELS: [string, string[]][] = [
  [ROUTER, [
    'anthropic/claude-haiku-4.5', 'anthropic/claude-sonnet-4.6', 'anthropic/claude-opus-4.7', 'anthropic/claude-opus-4.8',
    'anthropic/claude-sonnet-5', 'anthropic/claude-sonnet-5.5', 'anthropic/claude-haiku-5.5', 'anthropic/claude-opus-5.6',
    'google/gemini-3.5-flash', 'google/gemini-3.8-flash', 'deepseek/deepseek-v4.1-flash', 'moonshotai/kimi-k3',
    'openai/gpt-5.6-sol', 'gryphe/mythomax-l2-13b', 'someone/unheard-of',
  ]],
  ['http://localhost:1234/v1', ['some-model']],
  ['https://proxy.example/v1/', ['claude-opus-5-5', 'claude-sonnet-4-5']],
  ['https://api.openai.com/v1', ['gpt-4.1', 'gpt-5.6']],
  ['https://api.deepseek.com/v1', ['deepseek-v4-pro']],
  ['https://api.x.ai/v1', ['grok-4.7']],
  ['https://api.moonshot.ai/v1', ['kimi-k3']],
  ['https://ollama.com/v1', ['unheard-of:cloud']],
  ['https://generativelanguage.googleapis.com/v1beta/openai', ['gemini-2.5-flash', 'gemini-3.5-flash', 'gemini-3.8-flash']],
];
const ASKED = MODELS.flatMap(([baseUrl, models]) => models.map((model) => ({ baseUrl, model })));
const TURNS = [
  '*The door is already open.*', '"You\'re late."', '"The tide held me up."', 'I hang up my coat.', '"Not there. That\'s the lamp\'s hook."',
  '"Where, then?"', 'She points. *Again.*', '"Mind the third step."', '…', 'I say nothing, and sit.',
];
const maybe = <T>(chance: number, value: T): T | undefined => (random() < chance ? value : undefined);
const COUNT = (text: string) => (text.trim() ? text.trim().split(/\s+/).length : 0);

await save(
  'requests',
  () => many(cases(ASKED.length * 14), (i) => {
    const { baseUrl, model } = ASKED[i % ASKED.length]!;
    const mode = pick(['send', 'send', 'send', 'swipe', 'regenerate', 'continue', 'impersonate']);
    const connection = {
      id: 'c', name: 'Test', provider: baseUrl === ROUTER ? 'openrouter' : 'custom', baseUrl,
      showReasoning: pick([true, true, false, undefined]),
      reportUsage: pick([undefined, undefined, true, false]),
      routing: maybe(0.3, {
        order: maybe(0.7, ['Anthropic', 'Google']), allow_fallbacks: pick([true, false, undefined]),
        quantizations: maybe(0.4, ['fp8']), middleOut: maybe(0.3, true),
      }),
    };
    // What the request itself takes from a preset. The rest of it only shapes the prompt.
    const settings = {
      temperature: pick([undefined, 1, 0.7, 1.15, 2]), top_p: pick([undefined, 1, 0.92]),
      frequency_penalty: pick([undefined, 0, 0.25]), presence_penalty: pick([undefined, 0, -0.1]),
      top_k: pick([undefined, 0, 40]), min_p: pick([undefined, 0, 0.05]), top_a: pick([undefined, 0, 0.1]),
      repetition_penalty: pick([undefined, 1, 1.1]), seed: pick([undefined, -1, 0, 7]), n: pick([undefined, 1, 1, 3]),
      openai_max_context: 32000, openai_max_tokens: pick([300, 900, 4000]), openai_max_tokens_unlimited: random() < 0.5,
      reasoning_effort: pick(['auto', 'auto', 'min', 'low', 'medium', 'high', 'max']),
    };
    let preset = {
      ...createDefaultPreset(), ...settings, stream_openai: true,
      names_behavior: pick([-1, 0, 0, 1, 2]), squash_system_messages: random() < 0.2, continue_prefill: random() < 0.4,
    };
    if (random() < 0.5) preset = updatePrompt(preset, 'jailbreak', { content: '[Stay in the scene.]' });
    if (random() < 0.3) {
      preset = updatePrompt(preset, 'nsfw', { content: '[Rain on the glass.]', injection_position: 1, injection_depth: pick([0, 1, 3]), role: pick(['system', 'user', 'assistant']) });
    }
    const character = {
      name: 'Wren', description: 'Wren keeps the lamp at Farrow Point.', personality: pick(['', 'Dry.']), scenario: pick(['', 'A long night.']),
      first_mes: '', mes_example: pick(['', '<START>\n{{user}}: Is anyone there?\n{{char}}: Mind the step.']), creator_notes: '', system_prompt: '',
      post_history_instructions: '', alternate_greetings: [], tags: [], creator: '', character_version: '', extensions: {},
    };
    // A reply is asked for again now and then, which is what decides whether a prompt's end is marked.
    const again = pick([0, 0.1, 0.5]);
    const count = (mode === 'send' || mode === 'impersonate' ? 2 : 1) + 2 * Math.floor(random() * 6);
    const messages = many(count, (at) => {
      const yours = at % 2 === 1;
      const takes = yours || at === 0 ? [''] : random() < again ? [`g${at}`, `h${at}`] : [`g${at}`, `g${at}`].slice(random() < 0.3 ? 0 : 1);
      const swipes = takes.map(() => pick(TURNS));
      return {
        id: `m${at}`, name: yours ? 'Sam' : 'Wren', is_user: yours, is_system: false, mes: swipes.at(-1)!, send_date: '',
        swipes, swipe_id: takes.length - 1,
        swipe_info: takes.map((id) => ({ send_date: '', extra: id ? { generation_id: id } : {} })),
      };
    });
    const note = maybe(0.5, { ...DEFAULT_AUTHOR_NOTE, text: '[The storm is an hour away.]', depth: pick([0, 1, 2, 4]), role: pick(['system', 'system', 'user']) });
    const loaded = chatReducer(initialChatState, {
      type: 'chat/loaded',
      chat: { id: 'chat-1', characterId: 'wren.png', title: 'T', created: 0, modified: 0, revision: 0, metadata: { persona: null, authorNote: note }, messages },
    });
    const started = chatReducer(loaded, { type: 'gen/started', mode, newId: 'p', name: 'Wren' });
    const effort = maybe(0.2, pick(['auto', 'low', 'high', 'max']));
    const request = prepareChatRequest({
      mode, started, preset, character, model: { ...connection, model }, persona: null, lore: null, nexusRecall: undefined, memoryMode: 'off',
      nexusSettings: DEFAULT_NEXUS, globalVariables: {}, chatReasoningEfforts: effort ? { c: { [model]: effort } } : {},
      countTokens: { countText: COUNT, countChat: (all: { content: string }[]) => all.reduce((sum, each) => sum + COUNT(each.content), 0) },
    });
    if (!request.ok) throw new Error(request.message);
    const ids = (message: { swipe_info?: { extra?: { generation_id?: string } }[] }) => (message.swipe_info ?? []).map((info) => info.extra?.generation_id ?? '');
    return {
      model, mode, connection, preset: settings, effort,
      chat: started.messages.map((message: { is_user: boolean }) => [message.is_user, ids(message)]),
      origins: request.assembled.origins, body: request.body,
    };
  }),
  'engine',
);

// --- A draft while it is typed ---

const { inkSegments } = await from('src/shell/ink.ts');
const DRAFT = [
  '*', '*', '"', '"', '“', '”', 'waves', ' and ', '\n', '`', '``', '```\n', '~~~\n', '{{', '}}', '{{char}}', '{{roll::1d6}}', '/hide', '/',
  '   ', '\t', 'ü', '😶‍🌫️', '\r\n', '{', '}', '~~~~\n', '````', "don't", '_2',
];
await save(
  'ink',
  () => many(cases(500), () => {
    const text = many(1 + Math.floor(random() * 14), () => pick(DRAFT)).join('');
    const parts = inkSegments(text).filter((part: { kind: string }) => part.kind !== 'plain');
    return { text, parts: parts.map((part: { kind: string; text: string }) => [part.kind, part.text]) };
  }),
);

// --- Slash commands ---

const { parseSlashCommand, slashCompletion } = await from('src/features/chat/slashCommands.ts');
const NAMES = ['hide', 'unhide', 'HIDE', 'jump', 'Jump', 'rename', 'reload', 'card', 'persona', 'roll', 'impersonate', 'imp', 'h', 'r', 're', 'x', '', '-'];
const ABOUT = ['', '', '3', '3-5', ' 5 - 2', '12 -14', '-1', '3d6+4', '2x6', 'd20', 'A colder  night', 'none', '3 4', 'ü', '\t7', '0-0', '007', '1.5', '3-', '--'];
await save(
  'commands',
  () => many(cases(400), () => {
    const text = pick(['/', '/', '/', '/', ' /', '', '//']) + pick(NAMES) + pick(['', ' ', '  ', '\n']) + pick(ABOUT) + pick(['', ' ']);
    const suggested = slashCompletion(text);
    return {
      text,
      read: parseSlashCommand(text),
      suggested: suggested && [suggested.suggestions.map((s: { name: string }) => s.name), suggested.completing],
    };
  }),
);

// --- Finding a macro ---

const { MACRO_CATALOG, MACRO_CATEGORY_LABELS } = await from('shared/prompt/macroCatalog.ts');
const { macroCompletion, macroInsertion } = await from('src/components/macroCompletion.ts');
type Macro = { name: string; aliases?: string[]; category: string; usage: string; description: string };
await save('catalog', () =>
  MACRO_CATALOG.map((m: Macro) => [m.name, m.aliases ?? [], MACRO_CATEGORY_LABELS[m.category], m.usage, m.description]),
);
const BRACES = ['{{', '{{', '{{ ', '{', '}}', '}', '\n', ':', '::', ' ', 'ro', 'R', 'char', 'var', 'user', '//', 'x', 'trim', 'ü', 'last', '😶‍🌫️'];
await save(
  'completions',
  () => many(cases(400), () => {
    const parts = many(1 + Math.floor(random() * 6), () => pick(BRACES));
    // Never in the middle of a letter, where no caret can be.
    const before = parts.slice(0, 1 + Math.floor(random() * parts.length)).join('');
    const text = parts.join('');
    const found = macroCompletion(text, before.length);
    const taken = found && macroInsertion(text, found, found.suggestions.at(-1));
    return {
      text,
      before,
      found: found && found.suggestions.map((s: Macro) => s.name),
      start: found && text.slice(0, found.start),
      taken: taken && [taken.text, taken.text.slice(0, taken.caret)],
    };
  }),
);

// --- The writing dots ---

const { SCENES, SCENE_NAMES, layoutStage, sceneFrame, createDirector } = await from('src/shell/writingDots.ts');
/** Numbers of its own for each question, so that the test can draw the same ones. */
const chance = (seed: number) => () => {
  seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
  return seed / 2 ** 32;
};
const KINDS = { disc: 1, arc: 3, rays: 4 };
const numbers = (shape: Record<string, number> & { kind: keyof typeof KINDS; role?: string }) => {
  const { kind, role, ...rest } = shape;
  return [role === 'bead' ? 2 : KINDS[kind], ...Object.values(rest)];
};
/** How many shapes there are, and their numbers added up, each counted as often as its place. */
const sums = (shapes: Parameters<typeof numbers>[0][]) => {
  const all = shapes.map(numbers);
  const sum = (column: number) => all.reduce((sum, row, i) => sum + (i + 1) * row[column]!, 0);
  return [shapes.length, ...many(7, sum)].map((n) => Number(n.toFixed(6)));
};
await save(
  'dots',
  () => SCENE_NAMES.flatMap((scene: string) => many(cases(3), () => {
    const fits = [748, 500, 260, 90].filter((width) => layoutStage(width).beads.length >= SCENES[scene].minBeads);
    const width = pick(fits);
    const seed = Math.floor(random() * 2 ** 31);
    const stage = layoutStage(width);
    const params = SCENES[scene].params(chance(seed), stage);
    const moments = many(8, () => {
      const t = Number(random().toFixed(4));
      return { t, sums: sums(sceneFrame(scene, t, stage, params)) };
    });
    return { scene, width, seed, moments };
  })),
  'app',
);
await save(
  'dots_order',
  () => many(cases(6), (i) => {
    const [width, seed, every] = [[748, 260, 90, 20][i % 4]!, Math.floor(random() * 2 ** 31), 0.4];
    const director = createDirector(chance(seed));
    const cues = many(40, (i) => {
      const { name, seconds, rest } = director.next(i * every, layoutStage(width));
      return { name, seconds, rest };
    });
    return { width, seed, every, cues };
  }),
  'app',
);

// --- The Arena ---

const { replay, previewVerdict } = await from('src/features/arena/elo.ts');
const { applyMerges, drawable } = await from('src/features/arena/merges.ts');
const { drawRound } = await from('src/features/arena/pairing.ts');
const { ratingIntervals } = await from('src/features/arena/intervals.ts');
const { headToHead, matchupOf } = await from('src/features/arena/matchups.ts');
const { viewSeries } = await from('src/features/arena/series.ts');
const stats = await from('src/shell/arenaStats.ts');
const { seedEntrants, bracketView } = await from('src/features/arena/tournament/bracket.ts');
const { tournamentLadder } = await from('src/features/arena/tournament/ladder.ts');

const FIGHTERS = ['a1', 'b2', 'c3', 'd4', 'e5', 'f6', '07', '18', '29', 'gone', 'g0'];
const ARENA_CARDS = ['ada.png', 'bo.png', 'cy.png'];
const VERDICTS = ['left', 'left', 'right', 'right', 'tie', 'bad'];
const prices = (connection: string, model: string) =>
  connection === 'free' ? null : { prompt: model.length / 1e6, completion: (model.length * 4) / 1e6 };
/** To nine places, which is all that reading a number back is sure of. */
const short = (number: number) => Number(number.toFixed(9));
/** A round in as few letters as it takes: when, the card, who, how it went, how many words, and what they used. */
type Fought = [number, number, string, string, string, number, number, (number | null)[]?, (number | null)[]?];
const fought = ([created, card, left, right, verdict, words, others, ...used]: Fought, at: number) => {
  const side = (contenderId: string, words: number, usage?: (number | null)[]) => ({
    contenderId,
    model: `model-${contenderId}${at % 7 === 0 ? '-new' : ''}`,
    provider: 'openrouter',
    text: many(words, (i) => (i % 9 ? 'word' : '\n word')).join(' '),
    ...(usage && {
      usage: {
        connectionId: at % 5 ? 'paid' : 'free',
        promptTokens: usage[0],
        completionTokens: usage[1],
        ms: 900,
        firstTokenMs: 80,
      },
    }),
  });
  const [a, b] = [side(left, words, used[0]), side(right, others, used[1])];
  return { id: `r${at}`, created, characterId: ARENA_CARDS[card], probe: 'Hi.', left: a, right: b, verdict };
};
await save(
  'arena',
  () => many(cases(24), (i) => {
    const pool = shuffled(FIGHTERS.slice(0, 9)).slice(0, i % 10);
    const here = shuffled(FIGHTERS).slice(0, 2 + Math.floor(random() * 9));
    let clock = 1_700_000_000_000;
    const rounds: Fought[] = many([0, 1, 5, 14, 40, 90][i % 6]!, () => {
      clock += 1 + Math.floor(random() ** 3 * 3_600_000 * 3);
      const [left, right] = shuffled(here);
      const words = () => Math.floor(random() * 30);
      const used = () => (random() < 0.7 ? [random() < 0.9 ? words() * 100 : null, words() * 10] : undefined);
      const round = [clock, Math.floor(random() * 3), left!, right!, pick(VERDICTS), words(), words()];
      return [...round, used() ?? null, used() ?? null] as unknown as Fought;
    });
    const merged = i % 3 ? {} : Object.fromEntries(many(1 + (i % 4), () => [pick(FIGHTERS), pick(FIGHTERS)]));
    const [seed, now] = [`seed ${i}`, clock + Math.floor(random() * 30 * 3_600_000)];
    const all = rounds.map((round, at) => fought(round.map((x) => x ?? undefined) as Fought, at));
    const contenders = pool.map((id) => ({ id, name: id, model: null, enabled: true }));
    const view = applyMerges(shuffled(all), contenders, merged);
    const { rows, series } = replay(view.rounds, view.contenders);
    const verdict = pick(VERDICTS);
    const sides = { left: { contenderId: here[0] }, right: { contenderId: here[1] } };
    const preview = previewVerdict(view.rounds, view.contenders, { ...sides, verdict });
    const move = (m: { before: number; after: number }) => [m.before, m.after];
    const cards = ARENA_CARDS.slice(0, 1 + (i % 3));
    const probes = many(1 + (i % 4), (n) => ({ id: String(n), text: '' }));
    const draw = drawRound({ contenders: view.contenders, cards, probes, rounds: view.rounds, seed });
    const record = (r: Record<string, number>) => [r.wins, r.losses, r.ties];
    const ordered = [...view.rounds].sort((a, b) => a.created - b.created);
    const lately = stats.latestSitting(view.rounds, view.contenders, now);
    const upset = (u: { number: number; winnerId: string; loserId: string; gap: number }) =>
      [u.number, u.winnerId, u.loserId, u.gap];
    const table = headToHead(view.rounds);
    const seen = rows.map((r: { contenderId: string }) => r.contenderId);
    const colours = viewSeries(seen, new Map(pool.map((id, at) => [id, at % 8])));
    const { left, right, tie, bad, bothBad } = stats.voteMix(ordered);
    const spend = stats.roundsCost(ordered, prices);
    type Row = Record<string, number> & { contenderId: string; model: string; provisional: boolean };
    return {
      pool, merged, rounds, seed, now, cards, cues: probes.length,
      collapsed: view.collapsed,
      own: FIGHTERS.filter((id) => drawable(view.canonical, id)),
      rows: rows.map((r: Row) => [r.contenderId, r.model, r.rating, ...record(r), r.rejected, r.provisional]),
      lines: series.map((line: { points: { rating: number; delta: number }[] }) =>
        line.points.map((point) => [point.rating, point.delta])),
      preview: [here[0], here[1], verdict, move(preview.left), move(preview.right)],
      draw: draw && [draw.characterId, Number(draw.probe.id), draw.left.id, draw.right.id],
      bands: [...ratingIntervals(view.rounds).values()].map((b) => [b.contenderId, b.low, b.high]),
      met: rows.map((a: Row) => rows.map((b: Row) => {
        const met = matchupOf(table, a.contenderId, b.contenderId);
        return [...record(met), met.rejected];
      })),
      colours: rows.map((r: Row) => colours.get(r.contenderId)),
      sittings: stats.sittings(ordered).map((s: { from: number; to: number }) => [s.from, s.to]),
      lately: lately && {
        everybody: [...lately.records].map(([id, r]) => [id, lately.moves.get(id), ...record(r)]),
        upset: lately.upset && upset(lately.upset),
      },
      form: rows.map((r: Row) => stats.form(ordered, r.contenderId).join('')),
      best: stats.bestPerCard(ordered).map((b: { characterId: string; rounds: number; leaders: Row[] }) =>
        [b.characterId, b.rounds, b.leaders.map((l) => [l.contenderId, ...record(l)])]),
      lengths: stats.lengthVsWins(ordered).map((l: Row) => [l.contenderId, l.words, short(l.share!)]),
      votes: [left, right, tie, bad],
      out: bothBad.map((b: Row) => [b.contenderId, short(b.share!)]),
      upsets: stats.upsets(ordered, view.contenders).map(upset),
      spend: [short(spend.usd), spend.tokens, spend.priced, spend.complete],
    };
  }),
);
await save(
  'tournaments',
  () => many(cases(20), (i) => {
    const pool = shuffled(FIGHTERS.slice(0, 9)).slice(0, i % 10);
    let clock = 1_700_000_000_000;
    const tournaments = many(i % 5, (n) => {
      const size = pick([4, 4, 8]);
      const entrants: string[] = seedEntrants(shuffled(FIGHTERS).slice(0, size), `seed ${i} ${n}`);
      const plan = { id: `t${n}`, name: 'Cup', created: n, status: 'active', size, entrants, stages: [] };
      const matches: Record<string, unknown>[] = [];
      for (let left = Math.floor(random() * size); left > 0; left--) {
        const next = bracketView({ ...plan, matches }).next!;
        const flip = random() < 0.5;
        const [a, b] = flip ? [next.rightId, next.leftId] : [next.leftId, next.rightId];
        const side = (contenderId: string) => ({ contenderId, model: `${contenderId} in ${n}`, provider: 'p', text: '' });
        clock += Math.floor(random() * 3) * 1000;
        const { stage, matchIndex } = next;
        const verdict = pick(['left', 'right']);
        matches.push({ id: `${matches.length}`, created: clock, stage, matchIndex, left: side(a), right: side(b), verdict });
      }
      return { ...plan, matches };
    });
    const picked = shuffled(FIGHTERS);
    type Slot = { leftId: string | null; rightId: string | null; winnerId: string | null };
    return {
      pool,
      tournaments: tournaments.map((t) => ({
        size: t.size,
        entrants: t.entrants,
        matches: t.matches.map((m: any) =>
          [m.created, m.stage, m.matchIndex, m.left.contenderId, m.right.contenderId, m.verdict === 'left']),
      })),
      picked, seed: `seed ${i}`, shuffled: seedEntrants(picked, `seed ${i}`),
      brackets: tournaments.map((t) => {
        const view = bracketView(t);
        return {
          slots: view.stages.flat().map((s: Slot) => [s.leftId, s.rightId, s.winnerId]),
          champion: view.championId,
          next: view.next && [view.next.stage, view.next.matchIndex],
          played: view.playedMatches,
        };
      }),
      ladder: tournamentLadder(tournaments, pool.map((id) => ({ id }))).map((row: Record<string, any>) => [
        row.contenderId, row.points, row.wins, row.losses, row.tournaments, row.titleIds, row.model, row.bestStage,
        row.byTournament.map((b: Record<string, unknown>) => [b.tournamentId, b.points, b.wins]),
      ]),
    };
  }),
);
