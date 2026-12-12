export interface DialogueRange {
  start: number;
  /** Exclusive. */
  end: number;
}

/**
 * Locate completed English double-quote pairs without crossing a line or a masked span.
 * The punctuation belongs to the range: colouring just the words leaves the quote marks
 * looking detached from the dialogue they delimit.
 */
export function dialogueRanges(text: string, eligible?: readonly boolean[]): DialogueRange[] {
  const ranges: DialogueRange[] = [];

  for (let index = 0; index < text.length; index += 1) {
    const open = text[index];
    if (open === '\n' || open === '\r' || eligible?.[index] === false) continue;
    const close = open === '"' ? '"' : open === '“' ? '”' : null;
    if (!close) continue;

    for (let cursor = index + 1; cursor < text.length; cursor += 1) {
      const char = text[cursor];
      if (char === '\n' || char === '\r') break;
      if (eligible?.[cursor] === false) break;
      if (char !== close) continue;

      ranges.push({ start: index, end: cursor + 1 });
      index = cursor;
      break;
    }
  }

  return ranges;
}

/** Return false inside Markdown code spans and fences without parsing the rest of Markdown. */
export function markdownEligibility(text: string): boolean[] {
  const eligible = new Array<boolean>(text.length).fill(true);
  let offset = 0;
  let fence: { marker: '`' | '~'; length: number } | null = null;

  for (const lineWithBreak of text.match(/.*(?:\r\n|\n|\r|$)/g) ?? []) {
    if (!lineWithBreak) continue;
    const line = lineWithBreak.replace(/(?:\r\n|\n|\r)$/, '');
    const fenceMatch = line.match(/^\s{0,3}(`{3,}|~{3,})/);

    if (fence) {
      eligible.fill(false, offset, offset + lineWithBreak.length);
      if (
        fenceMatch &&
        fenceMatch[1]![0] === fence.marker &&
        fenceMatch[1]!.length >= fence.length
      ) {
        fence = null;
      }
      offset += lineWithBreak.length;
      continue;
    }

    if (fenceMatch) {
      const run = fenceMatch[1]!;
      fence = { marker: run[0] as '`' | '~', length: run.length };
      eligible.fill(false, offset, offset + lineWithBreak.length);
      offset += lineWithBreak.length;
      continue;
    }

    let cursor = 0;
    while (cursor < line.length) {
      if (line[cursor] !== '`') {
        cursor += 1;
        continue;
      }
      let runEnd = cursor + 1;
      while (line[runEnd] === '`') runEnd += 1;
      const marker = line.slice(cursor, runEnd);
      const close = line.indexOf(marker, runEnd);
      if (close < 0) {
        cursor = runEnd;
        continue;
      }
      eligible.fill(false, offset + cursor, offset + close + marker.length);
      cursor = close + marker.length;
    }

    offset += lineWithBreak.length;
  }

  return eligible;
}

export type EmphasisKind = 'em' | 'strong';

export interface EmphasisRange {
  /** Inclusive index of the opening delimiter run — hidden, never rendered. */
  delimStart: number;
  /** Inclusive index of the first content character, after the opening delimiter. */
  start: number;
  /** Exclusive index of the last content character, before the closing delimiter. */
  end: number;
  /** Exclusive index of the closing delimiter run — hidden, never rendered. */
  delimEnd: number;
  kind: EmphasisKind;
}

export interface StreamSegment {
  text: string;
  /** A delimiter run: part of the text but never rendered, like a consumed markdown delimiter. */
  hidden: boolean;
  dialogue: boolean;
  /**
   * Kinds of emphasis whose content ranges fully contain this segment, closed-first.
   * Delimiters themselves fall outside every content range, so they render literally
   * rather than being styled — combined with `hidden` that is what removes them.
   */
  emphasis: EmphasisKind[];
}

/**
 * Find `*em*` and `**strong**` pairs without parsing markdown. A run of asterisks opens
 * when the text after the run is not whitespace (so `* bullets` stay literal) and closes
 * when the text before it is not. Runs of two open strong, single runs open em, and a run
 * can close then reopen (e.g. `*a**b*`); deeper nesting is approximated — the settled
 * markdown render is authoritative. An opener that never closes reaches the end of the
 * text: mid-stream that is "emphasis in progress", hidden until its pair arrives.
 */
export function emphasisRanges(text: string, eligible?: readonly boolean[]): EmphasisRange[] {
  const ranges: EmphasisRange[] = [];
  const stack: { kind: EmphasisKind; delimStart: number; contentStart: number }[] = [];

  const escaped = (index: number): boolean => {
    let backslashes = 0;
    for (let i = index - 1; i >= 0 && text[i] === '\\'; i -= 1) backslashes += 1;
    return backslashes % 2 === 1;
  };

  let index = 0;
  while (index < text.length) {
    if (text[index] !== '*' || eligible?.[index] === false || escaped(index)) {
      index += 1;
      continue;
    }
    let runEnd = index + 1;
    while (runEnd < text.length && text[runEnd] === '*') runEnd += 1;
    const runLength = runEnd - index;

    let consumed = 0;
    while (consumed < runLength && stack.length > 0) {
      const top = stack[stack.length - 1]!;
      const need = top.kind === 'strong' ? 2 : 1;
      if (runLength - consumed < need) break;
      if (index === 0 || /\s/.test(text[index - 1]!)) break;
      stack.pop();
      ranges.push({
        delimStart: top.delimStart,
        start: top.contentStart,
        end: index,
        delimEnd: runEnd,
        kind: top.kind,
      });
      consumed += need;
    }

    const opens = runEnd >= text.length || !/\s/.test(text[runEnd]!);
    if (opens && runLength - consumed >= 2) {
      stack.push({ kind: 'strong', delimStart: index, contentStart: runEnd });
      consumed += 2;
    }
    if (opens && runLength - consumed >= 1) {
      stack.push({ kind: 'em', delimStart: index, contentStart: runEnd });
      consumed += 1;
    }

    index = runEnd;
  }

  for (const open of stack) {
    if (open.contentStart < text.length) {
      ranges.push({
        delimStart: open.delimStart,
        start: open.contentStart,
        end: text.length,
        delimEnd: open.contentStart,
        kind: open.kind,
      });
    }
  }

  return ranges;
}

/**
 * Split streamed text into segments tagged with dialogue and emphasis, both approximated
 * from the same eligibility mask in one pass over the text. Delimiter runs become their
 * own `hidden` segments — the renderer drops them, exactly as markdown consumes them.
 */
export function streamSegments(markdown: string): StreamSegment[] {
  if (!markdown) return [];
  const eligible = markdownEligibility(markdown);
  const emphasis = emphasisRanges(markdown, eligible);
  const dialogue = dialogueRanges(markdown, eligible);
  if (emphasis.length === 0 && dialogue.length === 0) {
    return [{ text: markdown, hidden: false, dialogue: false, emphasis: [] }];
  }

  const cuts = new Set<number>([0, markdown.length]);
  for (const range of emphasis) {
    cuts.add(range.delimStart);
    cuts.add(range.start);
    cuts.add(range.end);
    cuts.add(range.delimEnd);
  }
  for (const range of dialogue) {
    cuts.add(range.start);
    cuts.add(range.end);
  }
  const points = [...cuts].sort((a, b) => a - b);

  // Segment `i` spans points[i]..points[i + 1]. Every range boundary is a cut, so a
  // segment lies wholly inside or wholly outside each range, and a range covers exactly
  // the segments from its start point's slot up to its end point's slot. Marking those
  // spans keeps this linear: testing every range against every segment made a long,
  // heavily formatted reply quadratic on every streamed frame.
  const count = points.length - 1;
  const slot = new Map<number, number>();
  for (let i = 0; i < points.length; i += 1) slot.set(points[i]!, i);

  const hiddenDelta = new Int32Array(count + 1);
  const dialogueDelta = new Int32Array(count + 1);
  const mark = (delta: Int32Array, from: number, to: number) => {
    if (from >= to) return;
    delta[slot.get(from)!]! += 1;
    delta[slot.get(to)!]! -= 1;
  };
  for (const range of emphasis) {
    mark(hiddenDelta, range.delimStart, range.start);
    mark(hiddenDelta, range.end, range.delimEnd);
  }
  for (const range of dialogue) mark(dialogueDelta, range.start, range.end);

  // A segment lists each kind once, ordered by the first range in `emphasis` that covers
  // it. Claiming segments in range order with a skip-ahead past claimed ones finds that
  // first range without revisiting a segment, however deeply ranges nest.
  const firstEm = new Int32Array(count).fill(-1);
  const firstStrong = new Int32Array(count).fill(-1);
  const freeEm = skipList(count);
  const freeStrong = skipList(count);
  emphasis.forEach((range, index) => {
    if (range.start >= range.end) return;
    const first = range.kind === 'em' ? firstEm : firstStrong;
    const free = range.kind === 'em' ? freeEm : freeStrong;
    const to = slot.get(range.end)!;
    for (let i = nextFree(free, slot.get(range.start)!); i < to; i = nextFree(free, i + 1)) {
      first[i] = index;
      free[i] = i + 1;
    }
  });

  const segments: StreamSegment[] = [];
  let hidden = 0;
  let inDialogue = 0;
  for (let i = 0; i < count; i += 1) {
    hidden += hiddenDelta[i]!;
    inDialogue += dialogueDelta[i]!;
    const em = firstEm[i]!;
    const strong = firstStrong[i]!;
    const kinds: EmphasisKind[] = [];
    if (em >= 0 && (strong < 0 || em < strong)) kinds.push('em');
    if (strong >= 0) kinds.push('strong');
    if (em >= 0 && strong >= 0 && strong < em) kinds.push('em');
    segments.push({
      text: markdown.slice(points[i]!, points[i + 1]!),
      hidden: hidden > 0,
      dialogue: inDialogue > 0,
      emphasis: kinds,
    });
  }
  return segments;
}

/** Slots `0..count - 1`, each pointing at itself while unclaimed; `count` is the sentinel. */
function skipList(count: number): Int32Array {
  const next = new Int32Array(count + 1);
  for (let i = 0; i <= count; i += 1) next[i] = i;
  return next;
}

/** The first unclaimed slot at or after `from`, compressing the path it walked. */
function nextFree(next: Int32Array, from: number): number {
  let root = from;
  while (next[root] !== root) root = next[root]!;
  let cursor = from;
  while (cursor !== root) {
    const after = next[cursor]!;
    next[cursor] = root;
    cursor = after;
  }
  return root;
}

interface HastText {
  type: 'text';
  value: string;
}

interface HastElement {
  type: 'element';
  tagName: string;
  properties?: Record<string, unknown>;
  children: HastNode[];
}

interface HastRoot {
  type: 'root';
  children: HastNode[];
}

type HastNode = HastText | HastElement | HastRoot | { type: string; [key: string]: unknown };

interface TextRef {
  node: HastText;
  parent: HastElement | HastRoot;
  start: number;
  end: number;
}

const TEXT_CONTAINERS = new Set(['p', 'h1', 'h2', 'h3', 'h4', 'h5', 'h6', 'td', 'th']);

function isElement(node: HastNode): node is HastElement {
  return node.type === 'element' && typeof (node as HastElement).tagName === 'string';
}

function collectTextGroups(container: HastElement): TextRef[][] {
  const groups: TextRef[][] = [];
  let current: TextRef[] = [];
  let offset = 0;

  const flush = () => {
    if (current.length > 0) groups.push(current);
    current = [];
    offset = 0;
  };

  const visit = (node: HastNode, parent: HastElement | HastRoot) => {
    if (node.type === 'text') {
      const text = node as HastText;
      current.push({ node: text, parent, start: offset, end: offset + text.value.length });
      offset += text.value.length;
      return;
    }
    if (!isElement(node)) return;
    if (node.tagName === 'code' || node.tagName === 'pre' || node.tagName === 'br') {
      flush();
      return;
    }
    for (const child of node.children) visit(child, node);
  };

  for (const child of container.children) visit(child, container);
  flush();
  return groups;
}

function wrapTextRef(ref: TextRef, ranges: DialogueRange[]): HastNode[] {
  const intersections = ranges
    .map((range) => ({
      start: Math.max(range.start, ref.start),
      end: Math.min(range.end, ref.end),
    }))
    .filter((range) => range.start < range.end);
  if (intersections.length === 0) return [ref.node];

  const children: HastNode[] = [];
  let cursor = ref.start;
  for (const range of intersections) {
    if (range.start > cursor) {
      children.push({
        type: 'text',
        value: ref.node.value.slice(cursor - ref.start, range.start - ref.start),
      });
    }
    children.push({
      type: 'element',
      tagName: 'span',
      properties: { className: ['message__dialogue'] },
      children: [
        {
          type: 'text',
          value: ref.node.value.slice(range.start - ref.start, range.end - ref.start),
        },
      ],
    });
    cursor = range.end;
  }
  if (cursor < ref.end) {
    children.push({ type: 'text', value: ref.node.value.slice(cursor - ref.start) });
  }
  return children;
}

function transformContainer(container: HastElement): void {
  for (const group of collectTextGroups(container)) {
    const text = group.map((ref) => ref.node.value).join('');
    const ranges = dialogueRanges(text);
    if (ranges.length === 0) continue;

    const byParent = new Map<HastElement | HastRoot, TextRef[]>();
    for (const ref of group) {
      const refs = byParent.get(ref.parent) ?? [];
      refs.push(ref);
      byParent.set(ref.parent, refs);
    }
    for (const [parent, refs] of byParent) {
      for (const ref of refs.reverse()) {
        const index = parent.children.indexOf(ref.node);
        if (index >= 0) parent.children.splice(index, 1, ...wrapTextRef(ref, ranges));
      }
    }
  }
}

/** Rehype plugin used by ReactMarkdown. Raw HTML remains disabled as before. */
export function rehypeDialogue() {
  return (tree: HastRoot) => {
    const visit = (node: HastNode) => {
      if (!isElement(node)) {
        if (node.type === 'root') for (const child of (node as HastRoot).children) visit(child);
        return;
      }
      if (TEXT_CONTAINERS.has(node.tagName)) {
        transformContainer(node);
        return;
      }
      for (const child of node.children) visit(child);
    };
    visit(tree);
  };
}
