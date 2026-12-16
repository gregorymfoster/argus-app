// Handles on the photo for placing a Linear or Radial Mask, as Lightroom draws them: a
// Linear Mask's two lines (full at the first, none at the second) and a Radial Mask's
// ellipse with its centre and edge. Drags report the moving Mask, then the final one.

import { useRef, useLayoutEffect, useState } from 'react';
import type { MaskRef } from '../domain/types';

type Placeable = Extract<MaskRef, { kind: 'linear' } | { kind: 'radial' }>;

export function toFrame(matrix: number[] | undefined, u: number, v: number) {
  const point = new DOMMatrix(matrix).transformPoint({ x: u, y: v });
  const clamp = (n: number) => Math.min(1, Math.max(0, n));
  return { x: clamp(point.x), y: clamp(point.y) };
}

export function MaskHandles({ mask, matrix, onChange }: { mask: Placeable; matrix?: number[]; onChange: (m: Placeable, done: boolean) => void }) {
  const box = useRef<HTMLDivElement>(null);
  const [aspect, setAspect] = useState(1);
  useLayoutEffect(() => {
    const node = box.current;
    if (!node) return;
    const size = () => { if (node.clientHeight) setAspect(node.clientWidth / node.clientHeight); };
    const observer = new ResizeObserver(size);
    observer.observe(node);
    size();
    return () => observer.disconnect();
  }, []);
  const drag = (move: (x: number, y: number, m: Placeable) => Placeable) => (e: React.PointerEvent) => {
    e.stopPropagation();
    e.preventDefault();
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    const start = mask;
    let last = mask;
    const at = (ev: PointerEvent) => {
      const b = box.current!.getBoundingClientRect();
      const { x, y } = toFrame(matrix, (ev.clientX - b.left) / b.width, (ev.clientY - b.top) / b.height);
      return [x, y] as const;
    };
    const onMove = (ev: PointerEvent) => {
      const [x, y] = at(ev);
      last = move(x, y, start);
      onChange(last, false);
    };
    const onUp = () => {
      el.removeEventListener('pointermove', onMove);
      el.removeEventListener('pointerup', onUp);
      onChange(last, true);
    };
    el.addEventListener('pointermove', onMove);
    el.addEventListener('pointerup', onUp);
  };
  const pct = (v: number) => `${v * 100}%`;

  const visible = new DOMMatrix(matrix).inverse();
  const place = (x: number, y: number) => {
    const p = visible.transformPoint({ x, y });
    return { left: pct(p.x), top: pct(p.y) };
  };

  if (mask.kind === 'radial') {
    const { x, y, rx, ry } = mask;
    // A crop can hide one end of an axis. Prefer the grip that is still on the Photo.
    const grip = (dx: number, dy: number) => {
      const a = visible.transformPoint({ x: x + dx, y: y + dy });
      if (a.x >= 0 && a.x <= 1 && a.y >= 0 && a.y <= 1) return place(x + dx, y + dy);
      return place(x - dx, y - dy);
    };
    return (
      <div ref={box} className="mask-handles" data-testid="mask-handles">
        <svg width="100%" height="100%" viewBox="0 0 1 1" preserveAspectRatio="none" aria-hidden="true">
          <ellipse cx={x} cy={y} rx={rx} ry={ry} transform={visible.toString()} fill="none" stroke="currentColor" strokeWidth={1.5} vectorEffect="non-scaling-stroke" />
        </svg>
        <span className="handle" title="Move" style={place(x, y)} onPointerDown={drag((px, py, m) => ({ ...(m as typeof mask), x: px, y: py }))} />
        <span className="handle edge" title="Width" style={grip(rx, 0)} onPointerDown={drag((px, _py, m) => ({ ...(m as typeof mask), rx: Math.max(0.02, Math.abs(px - (m as typeof mask).x)) }))} />
        <span className="handle edge" title="Height" style={grip(0, -ry)} onPointerDown={drag((_px, py, m) => ({ ...(m as typeof mask), ry: Math.max(0.02, Math.abs(py - (m as typeof mask).y)) }))} />
      </div>
    );
  }
  const { from, to } = mask;
  // The two lines across the frame, perpendicular to from → to.
  const a = visible.transformPoint(from);
  const b = visible.transformPoint(to);
  const ang = Math.atan2(b.y - a.y, (b.x - a.x) * aspect) * (180 / Math.PI) + 90;
  return (
    <div ref={box} className="mask-handles" data-testid="mask-handles">
      <span className="linear-line full" style={{ ...place(from.x, from.y), transform: `translate(-50%, -50%) rotate(${ang}deg)` }} />
      <span className="linear-line" style={{ ...place(to.x, to.y), transform: `translate(-50%, -50%) rotate(${ang}deg)` }} />
      <span className="handle" title="Full effect" style={place(from.x, from.y)} onPointerDown={drag((px, py, m) => ({ ...(m as typeof mask), from: { x: px, y: py } }))} />
      <span className="handle edge" title="No effect" style={place(to.x, to.y)} onPointerDown={drag((px, py, m) => ({ ...(m as typeof mask), to: { x: px, y: py } }))} />
    </div>
  );
}
