import { describe, expect, test } from 'bun:test';
import {
  createSseParser,
  createStreamAccumulator,
  extractError,
  isErrorStop,
  isFilteredStop,
  isLengthCutoff,
  parseCompletion,
  type SseFrame,
} from './sse.ts';
import type { ProviderToolCall } from './types.ts';

/** Wrap a delta the way an OpenAI-compatible stream does. */
function chunk(content: string): string {
  return `data: ${JSON.stringify({ choices: [{ index: 0, delta: { content } }] })}\n\n`;
}

function frame(data: string): SseFrame {
  return { data };
}

describe('how a reply ended', () => {
  test('a provider content filter is a filter stop, not a length cutoff', () => {
    // Gemini's OpenAI-compatible layer says `content_filter`, sometimes with a detail
    // suffix; its native vocabulary can reach us verbatim when a layer passes it on.
    expect(isFilteredStop('content_filter')).toBe(true);
    expect(isFilteredStop('content_filter: OTHER')).toBe(true);
    expect(isFilteredStop('SAFETY')).toBe(true);
    expect(isFilteredStop('RECITATION')).toBe(true);
    expect(isLengthCutoff('content_filter')).toBe(false);
  });

  test('a complete reply and a token cut are not filter stops', () => {
    expect(isFilteredStop('stop')).toBe(false);
    expect(isFilteredStop('length')).toBe(false);
    expect(isFilteredStop(null)).toBe(false);
    expect(isFilteredStop(undefined)).toBe(false);
  });

  test("Claude's refusal is a filter stop, and an upstream error is its own kind", () => {
    expect(isFilteredStop('refusal')).toBe(true);
    expect(isErrorStop('error')).toBe(true);
    expect(isErrorStop('stop')).toBe(false);
    expect(isFilteredStop('error')).toBe(false);
    expect(isErrorStop(null)).toBe(false);
  });

  test('a refusal OpenRouter reports only natively is still named, streamed or whole', () => {
    const choice = { finish_reason: 'stop', native_finish_reason: 'refusal' };
    const accumulator = createStreamAccumulator();
    const streamed = accumulator.push(
      frame(JSON.stringify({ choices: [{ index: 0, delta: { content: 'I' }, ...choice }] })),
    );
    expect(streamed?.finishReason).toBe('refusal');
    const whole = parseCompletion({ choices: [{ message: { content: 'I' }, ...choice }] });
    expect(whole.finishReason).toBe('refusal');
    // An ordinary native reason never replaces the normalised one.
    const plain = parseCompletion({
      choices: [
        { message: { content: 'I' }, finish_reason: 'stop', native_finish_reason: 'end_turn' },
      ],
    });
    expect(plain.finishReason).toBe('stop');
  });
});

describe('provider error details', () => {
  test('a Google error array is surfaced from both a response body and a stream', () => {
    const error = [
      { error: { code: 400, message: 'Function call is missing a thought_signature.' } },
    ];
    expect(parseCompletion(error).error).toBe('Function call is missing a thought_signature.');
    expect(createStreamAccumulator().push(frame(JSON.stringify(error)))?.error).toBe(
      'Function call is missing a thought_signature.',
    );
  });

  test('a gateway wrapper includes the underlying provider rejection', () => {
    expect(
      extractError({
        error: {
          message: 'Provider returned error',
          code: 400,
          metadata: { raw: JSON.stringify({ error: { message: 'Invalid thought signature.' } }) },
        },
      }),
    ).toBe('Provider returned error: Invalid thought signature.');
  });

  test('plain-text provider details and ordinary errors stay readable', () => {
    expect(
      extractError({
        error: { message: 'Provider returned error', metadata: { raw: 'Bad tool call' } },
      }),
    ).toBe('Provider returned error: Bad tool call');
    expect(extractError({ error: { message: 'Rate limited' } })).toBe('Rate limited');
    expect(extractError({ choices: [] })).toBeNull();
  });
});

describe('framing', () => {
  test('a complete frame is emitted', () => {
    const parser = createSseParser();
    expect(parser.push('data: hello\n\n')).toEqual([{ data: 'hello' }]);
  });

  test('a frame split across two pushes yields exactly one frame', () => {
    // The case that matters: network chunks land mid-JSON, so a parser that treats each
    // chunk as a frame produces a JSON.parse error and kills the stream.
    const parser = createSseParser();
    expect(parser.push('data: {"cho')).toEqual([]);
    expect(parser.push('ices":[{"delta":{"content":"hi"}}]}\n\n')).toEqual([
      { data: '{"choices":[{"delta":{"content":"hi"}}]}' },
    ]);
  });

  test('a separator split across pushes still terminates', () => {
    const parser = createSseParser();
    expect(parser.push('data: hello\n')).toEqual([]);
    expect(parser.push('\n')).toEqual([{ data: 'hello' }]);
  });

  test('several frames in one chunk all come out', () => {
    const parser = createSseParser();
    expect(parser.push('data: a\n\ndata: b\n\ndata: c\n\n')).toEqual([
      { data: 'a' },
      { data: 'b' },
      { data: 'c' },
    ]);
  });

  test('both \\r\\n\\r\\n and \\n\\n terminate a frame', () => {
    expect(createSseParser().push('data: a\r\n\r\n')).toEqual([{ data: 'a' }]);
    expect(createSseParser().push('data: b\n\n')).toEqual([{ data: 'b' }]);
    expect(createSseParser().push('data: c\r\r')).toEqual([{ data: 'c' }]);
  });

  test('multi-line data fields join with a newline, per the SSE spec', () => {
    const parser = createSseParser();
    expect(parser.push('data: line one\ndata: line two\n\n')).toEqual([
      { data: 'line one\nline two' },
    ]);
  });

  test('an event name is carried through', () => {
    const parser = createSseParser();
    expect(parser.push('event: ping\ndata: {}\n\n')).toEqual([{ event: 'ping', data: '{}' }]);
  });

  test('OpenRouter keepalive comments are ignored and do not end the stream', () => {
    // OpenRouter emits ": OPENROUTER PROCESSING" between tokens on slow models.
    const parser = createSseParser();
    expect(parser.push(': OPENROUTER PROCESSING\n\n')).toEqual([]);
    expect(parser.push('data: still here\n\n')).toEqual([{ data: 'still here' }]);
  });

  test('a comment sharing a block with data does not suppress the data', () => {
    const parser = createSseParser();
    expect(parser.push(': keepalive\ndata: payload\n\n')).toEqual([{ data: 'payload' }]);
  });

  test('only one space after the colon is stripped', () => {
    const parser = createSseParser();
    expect(parser.push('data:  two spaces\n\n')).toEqual([{ data: ' two spaces' }]);
    expect(parser.push('data:none\n\n')).toEqual([{ data: 'none' }]);
  });

  test('flush emits a trailing frame that never got its terminator', () => {
    const parser = createSseParser();
    expect(parser.push('data: dangling')).toEqual([]);
    expect(parser.flush()).toEqual([{ data: 'dangling' }]);
    expect(parser.flush()).toEqual([]);
  });

  test('flush on whitespace-only leftovers emits nothing', () => {
    const parser = createSseParser();
    parser.push('data: a\n\n\n');
    expect(parser.flush()).toEqual([]);
  });
});

describe('accumulation', () => {
  test('push returns the full accumulated text, never the delta', () => {
    // This is the property the throttled UI depends on: if the consumer assigns rather
    // than appends, a dropped frame costs nothing.
    const accumulator = createStreamAccumulator();
    const parser = createSseParser();

    let last = '';
    for (const piece of ['Hello', ', ', 'world']) {
      for (const f of parser.push(chunk(piece))) {
        last = accumulator.push(f)?.content ?? last;
      }
    }

    expect(last).toBe('Hello, world');
    expect(accumulator.snapshot().content).toBe('Hello, world');
  });

  test('a seed prefixes the accumulation, for continue', () => {
    const accumulator = createStreamAccumulator('The door creaked');
    const parser = createSseParser();
    const [f] = parser.push(chunk(' open.'));
    expect(accumulator.push(f!)?.content).toBe('The door creaked open.');
  });

  test('[DONE] ends the stream once', () => {
    const accumulator = createStreamAccumulator();
    expect(accumulator.push(frame('[DONE]'))?.done).toBe(true);
    expect(accumulator.push(frame('[DONE]'))).toBeNull();
  });

  test('a usage-only final chunk with empty choices does not throw', () => {
    // What stream_options / usage:{include:true} returns as the last chunk.
    const accumulator = createStreamAccumulator();
    const state = accumulator.push(
      frame(JSON.stringify({ choices: [], usage: { prompt_tokens: 100, completion_tokens: 20 } })),
    );
    expect(state?.usage).toEqual({ prompt_tokens: 100, completion_tokens: 20 });
    expect(state?.content).toBe('');
  });

  test('both reasoning and reasoning_content land in reasoning', () => {
    const openrouter = createStreamAccumulator();
    expect(
      openrouter.push(frame(JSON.stringify({ choices: [{ delta: { reasoning: 'Thinking…' } }] })))
        ?.reasoning,
    ).toBe('Thinking…');

    const other = createStreamAccumulator();
    expect(
      other.push(frame(JSON.stringify({ choices: [{ delta: { reasoning_content: 'Hmm.' } }] })))
        ?.reasoning,
    ).toBe('Hmm.');
  });

  test('reasoning accumulates separately from content', () => {
    const accumulator = createStreamAccumulator();
    accumulator.push(frame(JSON.stringify({ choices: [{ delta: { reasoning: 'a' } }] })));
    accumulator.push(frame(JSON.stringify({ choices: [{ delta: { content: 'X' } }] })));
    accumulator.push(frame(JSON.stringify({ choices: [{ delta: { reasoning: 'b' } }] })));

    const state = accumulator.snapshot();
    expect(state.reasoning).toBe('ab');
    expect(state.content).toBe('X');
  });

  test('Google thought tags are split from streamed content', () => {
    const accumulator = createStreamAccumulator();
    accumulator.push(frame(JSON.stringify({ choices: [{ delta: { content: '<thought>plan' } }] })));
    accumulator.push(
      frame(JSON.stringify({ choices: [{ delta: { content: ' first</thought>' } }] })),
    );
    accumulator.push(frame(JSON.stringify({ choices: [{ delta: { content: 'answer' } }] })));

    expect(accumulator.snapshot()).toMatchObject({
      reasoning: 'plan first',
      content: 'answer',
    });
  });

  test('Google thought tags may be split across streaming deltas', () => {
    const accumulator = createStreamAccumulator();
    accumulator.push(frame(JSON.stringify({ choices: [{ delta: { content: '<thou' } }] })));
    accumulator.push(
      frame(JSON.stringify({ choices: [{ delta: { content: 'ght>plan</thought>answer' } }] })),
    );

    expect(accumulator.snapshot()).toMatchObject({
      reasoning: 'plan',
      content: 'answer',
    });
  });

  test('finish_reason and model are captured', () => {
    const accumulator = createStreamAccumulator();
    const state = accumulator.push(
      frame(JSON.stringify({ model: 'gpt-4o', choices: [{ finish_reason: 'stop', delta: {} }] })),
    );
    expect(state?.finishReason).toBe('stop');
    expect(state?.model).toBe('gpt-4o');
  });

  test('an error object inside a 200 stream surfaces and stops the stream', () => {
    const accumulator = createStreamAccumulator();
    const state = accumulator.push(
      frame(JSON.stringify({ error: { message: 'Rate limit exceeded' } })),
    );
    expect(state?.error).toBe('Rate limit exceeded');
    expect(state?.done).toBe(true);
  });

  test('a bare string error is also recognised', () => {
    const accumulator = createStreamAccumulator();
    expect(accumulator.push(frame(JSON.stringify({ error: 'upstream exploded' })))?.error).toBe(
      'upstream exploded',
    );
  });

  test('non-JSON data is ignored rather than aborting a working stream', () => {
    const accumulator = createStreamAccumulator();
    expect(accumulator.push(frame('not json at all'))).toBeNull();
    expect(accumulator.push(frame(''))).toBeNull();
    // The stream keeps working afterwards.
    const parser = createSseParser();
    const [f] = parser.push(chunk('fine'));
    expect(accumulator.push(f!)?.content).toBe('fine');
  });

  test('a frame that changes nothing returns null', () => {
    const accumulator = createStreamAccumulator();
    expect(accumulator.push(frame(JSON.stringify({ choices: [{ delta: {} }] })))).toBeNull();
  });

  test('snapshots are fresh objects, safe to hold across renders', () => {
    const accumulator = createStreamAccumulator();
    const first = accumulator.snapshot();
    accumulator.push(frame(JSON.stringify({ choices: [{ delta: { content: 'x' } }] })));
    expect(first.content).toBe('');
    expect(accumulator.snapshot().content).toBe('x');
  });
});

describe('multi-choice completions', () => {
  /** A delta for one specific completion, as a stream with `n > 1` interleaves them. */
  function delta(index: number, content: string): SseFrame {
    return frame(JSON.stringify({ choices: [{ index, delta: { content } }] }));
  }

  test('a single-choice stream reports no alternates at all', () => {
    // The regression that matters: `n: 1` is almost every request, and it must produce
    // exactly the state it always did.
    const accumulator = createStreamAccumulator();
    accumulator.push(delta(0, 'Hello.'));
    expect(accumulator.snapshot().alternates).toBeUndefined();
  });

  test('interleaved deltas stay with their own completion', () => {
    // Taking choices[0] of each chunk — what this did before — splices all three into one.
    const accumulator = createStreamAccumulator();
    accumulator.push(delta(0, 'The '));
    accumulator.push(delta(1, 'A '));
    accumulator.push(delta(2, 'One '));
    accumulator.push(delta(1, 'cat'));
    accumulator.push(delta(0, 'dog'));
    accumulator.push(delta(2, 'bird'));

    const state = accumulator.snapshot();
    expect(state.content).toBe('The dog');
    expect(state.alternates?.map((choice) => choice.content)).toEqual(['A cat', 'One bird']);
  });

  test('several choices inside one chunk are all read', () => {
    const accumulator = createStreamAccumulator();
    accumulator.push(
      frame(
        JSON.stringify({
          choices: [
            { index: 0, delta: { content: 'first' } },
            { index: 1, delta: { content: 'second' } },
          ],
        }),
      ),
    );

    const state = accumulator.snapshot();
    expect(state.content).toBe('first');
    expect(state.alternates?.[0]?.content).toBe('second');
  });

  test('deltas with no index at all belong to the first completion', () => {
    // Some proxies omit `index`. Treating that as choice 0 is what keeps them working.
    const accumulator = createStreamAccumulator();
    accumulator.push(frame(JSON.stringify({ choices: [{ delta: { content: 'hi ' } }] })));
    accumulator.push(frame(JSON.stringify({ choices: [{ delta: { content: 'there' } }] })));

    const state = accumulator.snapshot();
    expect(state.content).toBe('hi there');
    expect(state.alternates).toBeUndefined();
  });

  test('reasoning and finish_reason are tracked per completion', () => {
    const accumulator = createStreamAccumulator();
    accumulator.push(
      frame(JSON.stringify({ choices: [{ index: 1, delta: { reasoning: 'Hmm' } }] })),
    );
    accumulator.push(delta(0, 'done'));
    accumulator.push(
      frame(JSON.stringify({ choices: [{ index: 1, finish_reason: 'length', delta: {} }] })),
    );
    accumulator.push(
      frame(JSON.stringify({ choices: [{ index: 0, finish_reason: 'stop', delta: {} }] })),
    );

    const state = accumulator.snapshot();
    expect(state.reasoning).toBe('');
    expect(state.finishReason).toBe('stop');
    expect(state.alternates?.[0]).toEqual({
      content: '',
      reasoning: 'Hmm',
      reasoningFields: { reasoning: 'Hmm' },
      finishReason: 'length',
    });
  });

  test('a gap in the indices is filled, never renumbered', () => {
    // An index has to keep meaning the same completion. Closing the gap would make the
    // stream's choice 2 arrive as alternate 1 and merge with whatever lands there next.
    const accumulator = createStreamAccumulator();
    accumulator.push(delta(0, 'primary'));
    accumulator.push(delta(2, 'third'));

    expect(accumulator.snapshot().alternates).toEqual([
      { content: '', reasoning: '', finishReason: null },
      { content: 'third', reasoning: '', finishReason: null },
    ]);
  });

  test('a nonsense index does not allocate an array of that size', () => {
    const accumulator = createStreamAccumulator();
    accumulator.push(delta(9999, 'x'));
    accumulator.push(delta(-1, 'y'));

    // Both fall back to the first choice rather than growing the array.
    expect(accumulator.snapshot().alternates).toBeUndefined();
    expect(accumulator.snapshot().content).toBe('xy');
  });

  test('the seed belongs to the reply being continued, not to the alternates', () => {
    const accumulator = createStreamAccumulator('We went');
    accumulator.push(delta(0, ' onward.'));
    accumulator.push(delta(1, ' back.'));

    const state = accumulator.snapshot();
    expect(state.content).toBe('We went onward.');
    expect(state.alternates?.[0]?.content).toBe(' back.');
  });
});

describe('non-streamed completions', () => {
  test('a normal response is read into the same shape', () => {
    const state = parseCompletion({
      model: 'gpt-4o',
      choices: [{ message: { role: 'assistant', content: 'Hello.' }, finish_reason: 'stop' }],
      usage: { prompt_tokens: 10, completion_tokens: 3, total_tokens: 13 },
    });

    expect(state.content).toBe('Hello.');
    expect(state.finishReason).toBe('stop');
    expect(state.model).toBe('gpt-4o');
    expect(state.usage).toEqual({ prompt_tokens: 10, completion_tokens: 3, total_tokens: 13 });
    expect(state.done).toBe(true);
  });

  test('reasoning is read from either field', () => {
    expect(
      parseCompletion({ choices: [{ message: { content: 'a', reasoning: 'why' } }] }).reasoning,
    ).toBe('why');
    expect(
      parseCompletion({ choices: [{ message: { content: 'a', reasoning_content: 'how' } }] })
        .reasoning,
    ).toBe('how');
  });

  test('Google thought tags are split from a non-streamed content body', () => {
    const state = parseCompletion({
      choices: [{ message: { content: '<thought>why</thought>answer' } }],
    });

    expect(state.reasoning).toBe('why');
    expect(state.content).toBe('answer');
  });

  test('a seed prefixes it, for a non-streamed continue', () => {
    expect(
      parseCompletion({ choices: [{ message: { content: ' onward.' } }] }, 'We went').content,
    ).toBe('We went onward.');
  });

  test('an error body surfaces as an error', () => {
    const state = parseCompletion({ error: { message: 'bad request' } });
    expect(state.error).toBe('bad request');
    expect(state.content).toBe('');
  });

  test('junk does not throw', () => {
    expect(parseCompletion(null).content).toBe('');
    expect(parseCompletion({ choices: [] }).content).toBe('');
  });

  test('one choice reports no alternates', () => {
    expect(
      parseCompletion({ choices: [{ message: { content: 'a' } }] }).alternates,
    ).toBeUndefined();
  });

  test('extra choices come back as alternates, in order', () => {
    const state = parseCompletion({
      choices: [
        { message: { content: 'first' }, finish_reason: 'stop' },
        { message: { content: 'second', reasoning: 'why' }, finish_reason: 'stop' },
        { message: { content: 'third' }, finish_reason: 'length' },
      ],
    });

    expect(state.content).toBe('first');
    expect(state.alternates).toEqual([
      {
        content: 'second',
        reasoning: 'why',
        reasoningFields: { reasoning: 'why' },
        finishReason: 'stop',
      },
      { content: 'third', reasoning: '', finishReason: 'length' },
    ]);
  });

  test('a seed prefixes only the first choice', () => {
    const state = parseCompletion(
      { choices: [{ message: { content: ' onward.' } }, { message: { content: ' back.' } }] },
      'We went',
    );

    expect(state.content).toBe('We went onward.');
    expect(state.alternates?.[0]?.content).toBe(' back.');
  });
});

describe('tool calls and reasoning continuity', () => {
  test('original reasoning fields survive streamed and complete responses, including empty strings', () => {
    for (const name of ['reasoning', 'reasoning_content', 'reasoning_text']) {
      const complete = parseCompletion({
        choices: [
          { message: { content: 'Answer', [name]: 'First second' }, finish_reason: 'stop' },
        ],
      });
      expect(complete.reasoningFields).toEqual({ [name]: 'First second' });
      const accumulator = createStreamAccumulator();
      for (const text of ['', 'First ', 'second']) {
        accumulator.push(frame(JSON.stringify({ choices: [{ delta: { [name]: text } }] })));
      }
      expect(accumulator.snapshot().reasoningFields).toEqual(complete.reasoningFields);
      expect(accumulator.snapshot().reasoning).toBe('First second');
      expect(
        parseCompletion({ choices: [{ message: { content: 'Answer', [name]: '' } }] })
          .reasoningFields,
      ).toEqual({ [name]: '' });
    }
  });

  test('inline thoughts remain display text and never contaminate original API reasoning', () => {
    const state = parseCompletion({
      choices: [
        {
          message: {
            content: '<think>Inline thought</think>Answer',
            reasoning_content: 'Original API thought',
          },
        },
      ],
    });
    expect(state.reasoning).toContain('Inline thought');
    expect(state.reasoningFields).toEqual({ reasoning_content: 'Original API thought' });
    expect(
      parseCompletion({ choices: [{ message: { content: '<think>Inline only</think>Answer' } }] })
        .reasoningFields,
    ).toBeUndefined();
  });

  test('reasoning aliases stay separate per choice and snapshots cannot change previous fields', () => {
    const accumulator = createStreamAccumulator();
    accumulator.push(
      frame(
        JSON.stringify({
          choices: [
            { index: 0, delta: { reasoning: 'Mirror', reasoning_content: 'Original' } },
            { index: 1, delta: { reasoning_content: 'Alternate' } },
          ],
        }),
      ),
    );
    const previous = accumulator.snapshot();
    accumulator.push(
      frame(JSON.stringify({ choices: [{ index: 0, delta: { reasoning_content: ' tail' } }] })),
    );
    expect(previous.reasoningFields).toEqual({
      reasoning: 'Mirror',
      reasoning_content: 'Original',
    });
    expect(previous.alternates?.[0]?.reasoningFields).toEqual({ reasoning_content: 'Alternate' });
    expect(accumulator.snapshot().reasoningFields).toEqual({
      reasoning: 'Mirror',
      reasoning_content: 'Original tail',
    });
    previous.reasoningFields!.reasoning_content = 'Changed by consumer';
    expect(accumulator.snapshot().reasoningFields?.reasoning_content).toBe('Original tail');
  });

  test('Google tool signatures survive a metadata-only delta after the arguments', () => {
    const accumulator = createStreamAccumulator();
    accumulator.push(
      frame(
        JSON.stringify({
          choices: [
            {
              delta: {
                tool_calls: [
                  {
                    index: 0,
                    id: 'google-call',
                    type: 'function',
                    function: { name: 'read_preset', arguments: '{}' },
                  },
                ],
              },
            },
          ],
        }),
      ),
    );
    const state = accumulator.push(
      frame(
        JSON.stringify({
          choices: [
            {
              delta: {
                tool_calls: [
                  {
                    index: 0,
                    extra_content: { google: { thought_signature: 'opaque-signature' } },
                  },
                ],
              },
              finish_reason: 'tool_calls',
            },
          ],
        }),
      ),
    );
    expect(state?.toolCalls).toEqual([
      {
        id: 'google-call',
        type: 'function',
        function: { name: 'read_preset', arguments: '{}' },
        extra_content: { google: { thought_signature: 'opaque-signature' } },
      },
    ]);
    // A consumer's saved snapshot must not mutate the accumulator's opaque metadata.
    const extra = state!.toolCalls![0]!.extra_content!;
    (extra.google as Record<string, unknown>).thought_signature = 'changed';
    expect(accumulator.snapshot().toolCalls?.[0]?.extra_content).toEqual({
      google: { thought_signature: 'opaque-signature' },
    });
  });

  test('Google signatures stay on their own parallel tool calls', () => {
    const calls: ProviderToolCall[] = [
      {
        id: 'signed',
        type: 'function',
        function: { name: 'read_preset', arguments: '{}' },
        extra_content: { google: { thought_signature: 'first-signature' } },
      },
      { id: 'unsigned', type: 'function', function: { name: 'read_preset', arguments: '{}' } },
    ];
    const state = parseCompletion({
      choices: [{ message: { content: null, tool_calls: calls }, finish_reason: 'tool_calls' }],
    });
    expect(state.toolCalls).toEqual(calls);
    expect(state.toolCalls?.[1]).not.toHaveProperty('extra_content');
  });

  test('Google message metadata survives empty streamed content and non-streamed responses', () => {
    const extra = { google: { thought_signature: 'text-signature' } };
    const accumulator = createStreamAccumulator();
    accumulator.push(frame(JSON.stringify({ choices: [{ delta: { content: 'Answer' } }] })));
    const state = accumulator.push(
      frame(
        JSON.stringify({
          choices: [{ delta: { content: '', extra_content: extra }, finish_reason: 'stop' }],
        }),
      ),
    );
    expect(state?.extraContent).toEqual(extra);
    expect(state?.content).toBe('Answer');
    expect(
      parseCompletion({
        choices: [{ message: { content: 'Answer', extra_content: extra }, finish_reason: 'stop' }],
      }).extraContent,
    ).toEqual(extra);
  });

  test('fragmented streamed tool arguments are accumulated into one complete call', () => {
    const accumulator = createStreamAccumulator();
    accumulator.push(
      frame(
        JSON.stringify({
          choices: [
            {
              delta: {
                tool_calls: [
                  {
                    index: 0,
                    id: 'call-1',
                    type: 'function',
                    function: { name: 'patch_preset', arguments: '{"expected' },
                  },
                ],
              },
            },
          ],
        }),
      ),
    );
    accumulator.push(
      frame(
        JSON.stringify({
          choices: [
            {
              delta: { tool_calls: [{ index: 0, function: { arguments: 'Revision":0}' } }] },
              finish_reason: 'tool_calls',
            },
          ],
        }),
      ),
    );

    expect(accumulator.snapshot().toolCalls).toEqual([
      {
        id: 'call-1',
        type: 'function',
        function: { name: 'patch_preset', arguments: '{"expectedRevision":0}' },
      },
    ]);
    expect(accumulator.snapshot().finishReason).toBe('tool_calls');
  });

  test('interleaved tool calls remain separated by their provider index', () => {
    const accumulator = createStreamAccumulator();
    accumulator.push(
      frame(
        JSON.stringify({
          choices: [
            {
              delta: {
                tool_calls: [
                  {
                    index: 0,
                    id: 'a',
                    type: 'function',
                    function: { name: 'read_preset', arguments: '{' },
                  },
                  {
                    index: 1,
                    id: 'b',
                    type: 'function',
                    function: { name: 'propose_test', arguments: '{"message":"Hi' },
                  },
                ],
              },
            },
          ],
        }),
      ),
    );
    accumulator.push(
      frame(
        JSON.stringify({
          choices: [
            {
              delta: {
                tool_calls: [
                  { index: 1, function: { arguments: '"}' } },
                  { index: 0, function: { arguments: '}' } },
                ],
              },
            },
          ],
        }),
      ),
    );

    expect(accumulator.snapshot().toolCalls?.map((call) => call.function.arguments)).toEqual([
      '{}',
      '{"message":"Hi"}',
    ]);
  });

  test('reasoning_details fragments are preserved for a following tool request', () => {
    const accumulator = createStreamAccumulator();
    accumulator.push(
      frame(
        JSON.stringify({
          choices: [
            {
              delta: {
                reasoning_details: [
                  { index: 0, type: 'reasoning.text', text: 'First ', signature: 'sig' },
                ],
              },
            },
          ],
        }),
      ),
    );
    accumulator.push(
      frame(
        JSON.stringify({
          choices: [
            { delta: { reasoning_details: [{ index: 0, type: 'reasoning.text', text: 'step' }] } },
          ],
        }),
      ),
    );

    expect(accumulator.snapshot().reasoningDetails).toEqual([
      expect.objectContaining({ type: 'reasoning.text', text: 'First step', signature: 'sig' }),
    ]);
  });

  test('non-streamed tool calls and reasoning details use the same state shape', () => {
    const state = parseCompletion({
      choices: [
        {
          finish_reason: 'tool_calls',
          message: {
            content: null,
            reasoning_details: [{ type: 'reasoning.summary', summary: 'Plan' }],
            tool_calls: [
              {
                id: 'call-1',
                type: 'function',
                function: { name: 'read_preset', arguments: '{}' },
              },
            ],
          },
        },
      ],
    });

    expect(state.toolCalls?.[0]?.function.name).toBe('read_preset');
    expect(state.reasoningDetails).toEqual([{ type: 'reasoning.summary', summary: 'Plan' }]);
  });
});

describe('output the completion count left out', () => {
  const usageOf = (usage: Record<string, unknown>) =>
    parseCompletion({ choices: [{ message: { content: 'x' }, finish_reason: 'stop' }], usage })
      .usage;

  test("Gemini's thinking, shown only in total_tokens, is billed output and reasoning", () => {
    // Measured on Google AI Studio's OpenAI-compatible endpoint.
    expect(usageOf({ prompt_tokens: 40, completion_tokens: 4, total_tokens: 248 })).toEqual({
      prompt_tokens: 40,
      completion_tokens: 208,
      total_tokens: 248,
      reasoning_tokens: 204,
    });
  });

  test('reasoning reported beside the completion is folded in once, not twice', () => {
    const usage = usageOf({
      prompt_tokens: 40,
      completion_tokens: 4,
      total_tokens: 244,
      completion_tokens_details: { reasoning_tokens: 200 },
    });
    expect(usage?.completion_tokens).toBe(204);
    expect(usage?.reasoning_tokens).toBe(200);
  });

  test('a total that adds up, or is missing, changes nothing', () => {
    expect(
      usageOf({
        prompt_tokens: 40,
        completion_tokens: 204,
        total_tokens: 244,
        completion_tokens_details: { reasoning_tokens: 200 },
      }),
    ).toEqual({
      prompt_tokens: 40,
      completion_tokens: 204,
      total_tokens: 244,
      reasoning_tokens: 200,
    });
    expect(usageOf({ prompt_tokens: 40, completion_tokens: 4 })).toEqual({
      prompt_tokens: 40,
      completion_tokens: 4,
    });
  });
});

describe('what the provider billed', () => {
  const usageOf = (usage: Record<string, unknown>) =>
    parseCompletion({ choices: [{ message: { content: 'x' }, finish_reason: 'stop' }], usage })
      .usage;

  test("OpenRouter's cost is read as dollars, zero included", () => {
    expect(usageOf({ prompt_tokens: 10, cost: 0.0012 })?.cost).toBe(0.0012);
    expect(usageOf({ prompt_tokens: 10, cost: 0 })?.cost).toBe(0);
  });

  test("with the user's own key, the upstream inference cost is added to OpenRouter's fee", () => {
    const usage = usageOf({
      cost: 0.0001,
      is_byok: true,
      cost_details: { upstream_inference_cost: 0.002 },
    });
    expect(usage?.cost).toBeCloseTo(0.0021, 10);
  });

  test('anything that is not a real amount is left out', () => {
    expect(usageOf({ prompt_tokens: 10, cost: -1 })?.cost).toBeUndefined();
    expect(usageOf({ prompt_tokens: 10, cost: '0.1' })?.cost).toBeUndefined();
    expect(usageOf({ prompt_tokens: 10 })?.cost).toBeUndefined();
  });
});

describe('usage detail and generation identity', () => {
  test('nested cached and reasoning counts are read off a usage-only final chunk', () => {
    const accumulator = createStreamAccumulator();
    const state = accumulator.push(
      frame(
        JSON.stringify({
          choices: [],
          usage: {
            prompt_tokens: 8421,
            completion_tokens: 612,
            total_tokens: 9033,
            prompt_tokens_details: { cached_tokens: 4096, cache_write_tokens: 512 },
            completion_tokens_details: { reasoning_tokens: 200 },
          },
        }),
      ),
    );
    expect(state?.usage).toEqual({
      prompt_tokens: 8421,
      completion_tokens: 612,
      total_tokens: 9033,
      cached_tokens: 4096,
      cache_write_tokens: 512,
      reasoning_tokens: 200,
    });
  });

  test('missing detail objects leave the counts absent rather than zero', () => {
    // Zero and "not reported" are different claims, and only one of them is billable.
    const accumulator = createStreamAccumulator();
    const state = accumulator.push(
      frame(JSON.stringify({ choices: [], usage: { prompt_tokens: 10, completion_tokens: 3 } })),
    );
    expect(state?.usage).toEqual({ prompt_tokens: 10, completion_tokens: 3 });
    expect(state?.usage?.cached_tokens).toBeUndefined();
    expect(state?.usage?.cache_write_tokens).toBeUndefined();
    expect(state?.usage?.reasoning_tokens).toBeUndefined();
  });

  test('a detail object carrying junk is ignored, not coerced', () => {
    const accumulator = createStreamAccumulator();
    const state = accumulator.push(
      frame(
        JSON.stringify({
          choices: [],
          usage: {
            completion_tokens: 3,
            prompt_tokens_details: { cached_tokens: 'lots', cache_write_tokens: 'lots' },
            completion_tokens_details: null,
          },
        }),
      ),
    );
    expect(state?.usage).toEqual({ completion_tokens: 3 });
  });

  test('the response id is captured from the first chunk that carries one', () => {
    const accumulator = createStreamAccumulator();
    accumulator.push(
      frame(JSON.stringify({ id: 'gen-abc', choices: [{ delta: { content: 'h' } }] })),
    );
    accumulator.push(
      frame(JSON.stringify({ id: 'gen-abc', choices: [{ delta: { content: 'i' } }] })),
    );
    const state = accumulator.snapshot();
    expect(state.id).toBe('gen-abc');
    expect(state.content).toBe('hi');
  });

  test('a stream with no id leaves it absent for the transport to fill in', () => {
    const accumulator = createStreamAccumulator();
    accumulator.push(frame(JSON.stringify({ choices: [{ delta: { content: 'hi' } }] })));
    expect(accumulator.snapshot().id).toBeUndefined();
  });

  test('parseCompletion captures the id and the detail counts too', () => {
    const state = parseCompletion({
      id: 'cmpl-42',
      model: 'glm-5.2',
      choices: [{ message: { content: 'done' }, finish_reason: 'stop' }],
      usage: {
        prompt_tokens: 40,
        completion_tokens: 4,
        prompt_tokens_details: { cached_tokens: 8, cache_write_tokens: 12 },
      },
    });
    expect(state.id).toBe('cmpl-42');
    expect(state.usage?.cached_tokens).toBe(8);
    expect(state.usage?.cache_write_tokens).toBe(12);
  });
});
