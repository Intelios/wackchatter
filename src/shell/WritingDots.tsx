/**
 * The writing dots: a reply's bubble while it waits for words.
 *
 * With Streaming off they play for the whole reply; with it on, until the first text or
 * thinking arrives. No words, no count: the accent dot and a faint row of dots across the line
 * play scenes (`writingDots.ts`), picked at random, bigger ones once the wait goes on. It knows
 * nothing about the reply. One flat canvas as wide as the bubble; under reduced motion the line
 * simply sits there.
 */

import { useEffect, useRef, useSyncExternalStore } from 'react';
import type { StreamStore } from '../features/chat/state/streamStore.ts';
import {
  type Cue,
  createDirector,
  type DotShape,
  LINE_HEIGHT,
  layoutStage,
  restFrame,
  sceneFrame,
} from './writingDots.ts';

export function WritingDots({ stream }: { stream: StreamStore }) {
  const boxRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  // Only the phase, for screen readers: a boolean, so the count of tokens never re-renders this.
  const thinking = useSyncExternalStore(stream.subscribe, () => {
    const snapshot = stream.getSnapshot();
    return !snapshot.text && Boolean(snapshot.reasoning);
  });

  useEffect(() => {
    const box = boxRef.current;
    const canvas = canvasRef.current;
    const ctx = canvas?.getContext('2d');
    if (!box || !canvas || !ctx) return;
    // The row's colour is the box's, the hero's the canvas's: both come from tokens in CSS.
    const faint = getComputedStyle(box).color;
    const accent = getComputedStyle(canvas).color;
    const still = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
    let stage = layoutStage(canvas.clientWidth);

    const paint = (shapes: DotShape[]) => {
      const dpr = window.devicePixelRatio || 1;
      const width = Math.round(stage.width * dpr);
      const height = Math.round(LINE_HEIGHT * dpr);
      if (canvas.width !== width || canvas.height !== height) {
        canvas.width = width;
        canvas.height = height;
      }
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      ctx.clearRect(0, 0, stage.width, LINE_HEIGHT);
      ctx.lineCap = 'round';
      for (const shape of shapes) {
        ctx.beginPath();
        if (shape.kind === 'disc') {
          ctx.ellipse(
            shape.x,
            shape.y,
            Math.max(0.01, shape.rx),
            Math.max(0.01, shape.ry),
            shape.rot,
            0,
            Math.PI * 2,
          );
          if (shape.role === 'hero') {
            ctx.globalAlpha = 1;
            ctx.fillStyle = accent;
            ctx.fill();
          } else {
            ctx.globalAlpha = 0.55;
            ctx.fillStyle = faint;
            ctx.fill();
            if (shape.flash > 0.01) {
              ctx.globalAlpha = shape.flash;
              ctx.fillStyle = accent;
              ctx.fill();
            }
          }
        } else {
          ctx.globalAlpha = 1;
          ctx.strokeStyle = accent;
          if (shape.kind === 'arc') {
            ctx.lineWidth = shape.width;
            ctx.arc(shape.x, shape.y, shape.radius, shape.from, shape.from + shape.sweep);
          } else {
            ctx.lineWidth = 1.5;
            const far = shape.from + shape.length;
            for (let i = 0; i < shape.count; i++) {
              const angle = (i * 2 * Math.PI) / shape.count + shape.turn;
              const cos = Math.cos(angle);
              const sin = Math.sin(angle);
              ctx.moveTo(shape.x + shape.from * cos, shape.y + shape.from * sin);
              ctx.lineTo(shape.x + far * cos, shape.y + far * sin);
            }
          }
          ctx.stroke();
        }
      }
      ctx.globalAlpha = 1;
    };

    let cue: Cue | null = null;
    const resize = new ResizeObserver(() => {
      const next = layoutStage(canvas.clientWidth);
      // A scene's parameters name row dots, so a row that changes size ends the scene.
      if (next.beads.length !== stage.beads.length) cue = null;
      stage = next;
      if (still) paint(restFrame(stage, 0));
    });
    resize.observe(box);

    if (still) {
      paint(restFrame(stage, 0));
      return () => resize.disconnect();
    }

    const director = createDirector(Math.random);
    let raf = 0;
    let last = performance.now();
    let elapsed = 0;
    let t = 0;
    let rest = 0.35;
    let breath = 0;
    const frame = (now: number) => {
      raf = requestAnimationFrame(frame);
      const dt = Math.min(0.05, (now - last) / 1000);
      last = now;
      elapsed += dt;
      if (cue) {
        t += dt / cue.seconds;
        if (t >= 1) {
          rest = cue.rest;
          cue = null;
          breath = 0;
        }
      } else {
        rest -= dt;
        breath += dt * 4.5;
        if (rest <= 0) {
          cue = director.next(elapsed, stage);
          t = 0;
        }
      }
      paint(cue ? sceneFrame(cue.name, t, stage, cue.params) : restFrame(stage, breath));
    };
    raf = requestAnimationFrame(frame);
    return () => {
      cancelAnimationFrame(raf);
      resize.disconnect();
    };
  }, []);

  return (
    <div ref={boxRef} className="w3-writing" role="status">
      <canvas ref={canvasRef} />
      <span className="wc-visually-hidden">{thinking ? 'Thinking…' : 'Writing…'}</span>
    </div>
  );
}
