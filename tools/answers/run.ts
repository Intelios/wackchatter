/**
 * Asks 3.3's own code what the right answers are, and writes them down for the Rust tests.
 *
 *     bun tools/answers/run.ts ../WackChatter-3
 *
 * Every question here is made up. The answers go into crates/story/tests/answers, and
 * `cargo test -p wackchatter-story` gives the same questions to the port.
 */

import { join, resolve } from 'node:path';

const [old] = process.argv.slice(2);
if (!old) throw new Error('Say where 3.3 is checked out.');
const from = (path: string) => import(join(resolve(old), path));
const out = join(import.meta.dir, '../../crates/story/tests/answers');

/** The same numbers every time, for each file on its own: adding a question to one leaves the rest. */
let state = 0;
const random = () => {
  state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
  return state / 2 ** 32;
};
const pick = <T>(list: readonly T[]): T => list[Math.floor(random() * list.length)]!;
const many = <T>(count: number, make: (i: number) => T): T[] => Array.from({ length: count }, (_, i) => make(i));

async function save(name: string, ask: () => unknown[]) {
  state = [...name].reduce((seed, letter) => Math.imul(seed, 31) + letter.charCodeAt(0), 0x2f6e2b1) >>> 0;
  const answers = ask();
  await Bun.write(join(out, `${name}.json`), `[\n${answers.map((a) => JSON.stringify(a)).join(',\n')}\n]\n`);
  console.log(`${name}: ${answers.length}`);
}

// --- Speech ---

const { dialogueRanges } = await from('src/features/chat/dialogue.ts');
const SCRAPS = ['"', '“', '”', '"', ' said ', 'no', '\n', '…', "don't", '😶‍🌫️', ' ', '\r\n', 'ü', '—', "'"];
await save(
  'speech',
  () => many(300, () => {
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
  () => many(120, (i) => {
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
  () => many(12, (i) => {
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
  mesExamples: '<START>\n{{char}}: Hm.',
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
  () => many(400, (i) => {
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
  () => many(300, () => {
    const description = many(Math.floor(random() * 12), () => pick(SAID)).join(pick(['', ' ']));
    return { description, intro: introLine(description) };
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
  () => many(600, () => {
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
  () => many(600, (i) => {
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
