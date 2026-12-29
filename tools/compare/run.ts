// The next request of every chat in a library, built by 3.3 and by this app, and held together.
//
//   bun tools/compare/run.ts <a copy of a library> <a checkout of 3.3>
//
// This is for real chats, so nothing in them is printed or kept: both sides write digests into a
// folder of its own, and it is gone afterwards. Each side works on a clone. 3.3 gets a pretend home
// folder too, since it keeps notes in the real one.

import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

const KINDS = ['send', 'swipe', 'regenerate', 'continue', 'impersonate'];
const SAYS = 'And then what happens?';

if (process.argv[2] === '--theirs') await theirs(process.argv[3]!, process.argv[4]!);
else await compare(resolve(process.argv[2] ?? ''), resolve(process.argv[3] ?? '../WackChatter-3'));

async function compare(library: string, checkout: string) {
  if (!(await Bun.file(join(library, 'wackchatter.json')).exists())) {
    throw new Error('Only a copy that this app made, please: bun tools/compare/run.ts <copy> <checkout of 3.3>');
  }
  const work = mkdtempSync(join(tmpdir(), 'wackchatter-compare-'));
  try {
    for (const side of ['ours', 'theirs']) {
      Bun.spawnSync(['cp', '-c', '-R', library, join(work, side)]);
      leaveOut(join(work, side));
    }
    mkdirSync(join(work, 'home'));
    const run = (command: string[], env = {}) =>
      Bun.spawn(command, { cwd: resolve(import.meta.dir, '../..'), stdout: 'inherit', stderr: 'inherit', env: { ...process.env, ...env } }).exited;
    const ended = await Promise.all([
      run(['cargo', 'run', '-q', '--profile', 'quick', '-p', 'wackchatter-engine', '--example', 'next', '--', join(work, 'ours'), work]),
      run(['bun', import.meta.path, '--theirs', checkout, work], { HOME: join(work, 'home'), WC_DATA_DIR: join(work, 'theirs') }),
    ]);
    if (ended.some(Boolean)) throw new Error('One of the two gave up.');
    // Without 3.3's two limits, everything goes in on both sides. As they are, every difference
    // left is one of the limits.
    report('Without the limits', work, 'lifted');
    report('As they are, with the preset that is picked', work, 'asis');
  } finally {
    rmSync(work, { recursive: true });
  }
}

/** What can't come out the same, or isn't meant to: `prompt::build`'s tests say why. */
function leaveOut(library: string) {
  for (const folder of ['presets', 'reference-presets']) {
    for (const file of readdirSync(join(library, folder)).filter((name) => name.endsWith('.json'))) {
      const path = join(library, folder, file);
      const text = readFileSync(path, 'utf8').replace(/\{\{(roll|random)[^{}]*\}\}|\{\{(model|maxContext|lastMessage)\}\}/g, '(left out)');
      const preset = JSON.parse(text);
      const words = { wi_format: '{0}', scenario_format: '{{scenario}}', personality_format: '{{personality}}' };
      for (const [key, plain] of Object.entries(words)) if (preset[key] === '') preset[key] = plain;
      writeFileSync(path, JSON.stringify(preset));
    }
  }
}

type Line = Record<string, any>;

function report(title: string, work: string, name: string) {
  const lines = (side: string): Line[] => readFileSync(join(work, `${side}-${name}.jsonl`), 'utf8').trim().split('\n').map((line) => JSON.parse(line));
  const key = (line: Line) => `${line.at} ${line.preset} ${line.kind}`;
  const ours = new Map(lines('ours').map((line) => [key(line), line]));
  const reasons = new Map<string, number>();
  const all = lines('theirs');
  for (const theirs of all) {
    const why = difference(ours.get(key(theirs)) ?? {}, theirs);
    if (why) reasons.set(why, (reasons.get(why) ?? 0) + 1);
  }
  const differ = [...reasons.values()].reduce((sum, count) => sum + count, 0);
  console.log(`${title}: ${all.length - differ} of ${all.length} requests are the same.`);
  for (const [why, count] of [...reasons].sort((a, b) => b[1] - a[1]).slice(0, 12)) console.log(`  ${count}: ${why}`);
}

/** The first thing that differs, by the names of its parts. Never what it says. */
function difference(ours: Line, theirs: Line): string | undefined {
  const same = (a: unknown, b: unknown) => Bun.deepEquals(a, b);
  for (const what of ['card', 'none', 'real']) if (!same(ours[what], theirs[what])) return what;
  for (const [at, message] of (theirs.sent ?? []).entries()) {
    const other = ours.sent[at] ?? [];
    const what = ['role', 'text', 'name', 'parts'].filter((_, field) => !same(message[field], other[field]));
    if (what.length) return `the ${what.join(' and ')} of ${message[3].join(' + ').slice(0, 80)}`;
  }
  for (const what of ['sent', 'counts', 'total', 'dropped', 'lore', 'marks']) if (!same(ours[what], theirs[what])) return what;
}

/** 3.3's side, from its own code. */
async function theirs(checkout: string, work: string) {
  const data = process.env.WC_DATA_DIR!;
  if (!data.startsWith(work) || !process.env.HOME!.startsWith(work)) throw new Error('This is only for a clone.');
  const from = (path: string) => import(`${checkout}/${path}`);
  const { getSettings } = await from('server/lib/settings.ts');
  const { chatStore } = await from('server/lib/chats.ts');
  const { getCharacter } = await from('server/lib/characters.ts');
  const { listPersonas } = await from('server/lib/personas.ts');
  const { getLorebook, listLorebooks } = await from('server/lib/lorebooks.ts');
  const { normalizePreset } = await from('shared/prompt/preset-io.ts');
  const { hashString } = await from('shared/prompt/macros.ts');
  const { memoizeCounter } = await from('shared/prompt/token-cache.ts');
  const { chatCachePoints, marksPromptEnd } = await from('shared/providers/promptCache.ts');
  const { chatReducer, initialChatState, toChatMessages } = await from('src/features/chat/state/chatReducer.ts');
  const { prepareChatRequest } = await from('src/features/chat/chatRequest.ts');
  const { composeLorebookSources } = await from('src/features/lore/useLorebooks.ts');
  const { worldInfoForChat } = await from('src/features/lore/worldInfoForChat.ts');
  const { loadCounter, encodingForModel } = await from('src/lib/tokenizer.ts');

  const hash = (text: string) => hashString(text).toString(16).padStart(8, '0');
  const settings = getSettings();
  const personas = listPersonas();
  const books = Object.fromEntries(listLorebooks().map((book: Line) => [book.id, getLorebook(book.id)]));
  const presets = ['presets', 'reference-presets'].flatMap((folder) =>
    readdirSync(join(data, folder)).filter((file) => file.endsWith('.json')).sort()
      .map((file) => [`${folder}/${file}`, normalizePreset(JSON.parse(readFileSync(join(data, folder, file), 'utf8')))] as const));
  const pick = settings.models.chat;
  const model = { ...settings.connections.find((each: Line) => each.id === pick.connectionId), model: pick.modelId };
  const countTokens = memoizeCounter(await loadCounter(encodingForModel(model.model, settings.tokenizerEncoding)));
  const ends: Line = { send: 'turn', regenerate: 'resend', swipe: 'resend', continue: 'once', impersonate: 'once' };
  const lines: Record<string, string[]> = { lifted: [], asis: [] };

  const ids = chatStore().listChats().map((chat: Line) => chat.id).sort();
  for (const [at, id] of ids.entries()) {
    const chat = chatStore().getChat(id);
    const card = getCharacter(chat.characterId)?.card?.data;
    if (!card) {
      for (const list of Object.values(lines)) list.push(JSON.stringify({ at, card: false }));
      continue;
    }
    const persona = personas.find((each: Line) => each.id === chat.metadata.persona) ?? null;
    // 3.3 leaves these names as they are where a preset names one of a card's texts. 4.0 doesn't.
    const names = (about: Line | null) => about && Object.fromEntries(Object.entries(about).map(([key, value]) => [
      key, typeof value === 'string' && key !== 'name'
        ? value.replace(/\{\{user\}\}|<USER>/gi, () => persona?.name ?? 'User').replace(/\{\{char\}\}|<BOT>|<CHAR>/gi, () => card.name)
        : value,
    ]));
    const [named, somebody] = [names(card), names(persona)];
    const sources = composeLorebookSources({
      character: card, linkedName: typeof card.extensions?.world === 'string' ? card.extensions.world : null, loaded: books,
      globalIds: settings.globalLorebooks ?? [], personaId: persona?.lorebookId ?? undefined,
    });
    const open = chatReducer(initialChatState, { type: 'chat/loaded', chat });
    const said = { type: 'message/appendUser', id: 'new', name: persona?.name ?? 'User', personaId: persona?.id ?? null, text: SAYS };
    const request = (label: Line, preset: Line) => {
      const state = label.kind === 'send' ? chatReducer(open, said) : open;
      const started = chatReducer(state, { type: 'gen/started', mode: label.kind, newId: 'reply', name: card.name });
      if (started.status === 'idle') return { ...label, none: true };
      const lore = worldInfoForChat({ sources, messages: toChatMessages(started), settings: settings.worldInfo, preset, chatId: id, countTokens });
      // What Nexus recalls is left out on both sides.
      const { inspection: it } = prepareChatRequest({
        mode: started.mode, started, model, preset, character: named, persona: somebody, lore, countTokens, nexusRecall: undefined,
        memoryMode: chat.metadata.memoryMode ?? settings.memoryMode, nexusSettings: settings.nexus, summarySettings: settings.summary,
        guidanceSettings: settings.guidance, globalVariables: settings.variables, regexScripts: settings.regexScripts,
      });
      return {
        ...label, real: started.mode, total: it.totalTokens, dropped: it.droppedMessages, counts: it.tokenCounts, lore: lore?.activated.length ?? 0,
        sent: it.messages.map((message: Line, at: number) => [message.role, hash(message.content), message.name ? hash(message.name) : null, it.origins[at]]),
        marks: chatCachePoints(it.origins, { end: marksPromptEnd(ends[started.mode], started.messages) }),
      };
    };
    for (const [name, preset] of presets) {
      for (const kind of KINDS) {
        const label = { at, preset: name, kind };
        lines.lifted!.push(JSON.stringify(request(label, { ...preset, openai_max_context: 1e9 })));
        if (name === `presets/${settings.presetId}.json`) lines.asis!.push(JSON.stringify(request(label, preset)));
      }
    }
  }
  for (const [name, list] of Object.entries(lines)) writeFileSync(join(work, `theirs-${name}.jsonl`), list.join('\n'));
}
