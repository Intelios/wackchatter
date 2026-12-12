import { expect, test } from 'bun:test';
import { createKeepAlive } from './keepAlive.ts';

test('makes each key once and hands back the same value', () => {
  let made = 0;
  const alive = createKeepAlive(3, (key) => ({ key, n: ++made }));
  const first = alive.get('/a');
  expect(alive.get('/a')).toBe(first);
  expect(made).toBe(1);
});

test('holds no more than the limit, letting the stalest go', () => {
  const alive = createKeepAlive(2, (key) => key);
  alive.get('/api/characters/a.png/image');
  alive.get('/api/characters/b.png/image');
  alive.get('/api/characters/c.png/image');
  expect(alive.keys()).toEqual(['/api/characters/b.png/image', '/api/characters/c.png/image']);
});

test('asking again keeps a key from going', () => {
  const alive = createKeepAlive(2, (key) => key);
  alive.get('/a');
  alive.get('/b');
  alive.get('/a');
  alive.get('/c');
  expect(alive.keys()).toEqual(['/a', '/c']);
});

test('a key that went is made afresh when asked for again', () => {
  let made = 0;
  const alive = createKeepAlive(1, () => ++made);
  alive.get('/a');
  alive.get('/b');
  expect(alive.get('/a')).toBe(3);
});

test('a falsy value still counts as held', () => {
  let made = 0;
  const alive = createKeepAlive(2, () => {
    made++;
    return undefined;
  });
  alive.get('/a');
  alive.get('/a');
  expect(made).toBe(1);
});
