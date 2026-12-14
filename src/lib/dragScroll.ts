import { useEffect, useRef } from "react";

/** Things that keep their own click/drag behaviour instead of panning. */
const INTERACTIVE =
  "button, a, input, textarea, select, label, [contenteditable='true'], [role='button'], [role='menu'], [aria-roledescription], [data-no-pan]";

function scrollsVertically(el: HTMLElement): boolean {
  const s = getComputedStyle(el);
  return (s.overflowY === "auto" || s.overflowY === "scroll") && el.scrollHeight > el.clientHeight;
}

/**
 * Click-and-drag on empty board space to scroll: left/right moves the board,
 * up/down scrolls the list (or the board, if it scrolls vertically) under the pointer.
 * Middle-button drags work anywhere. A short move threshold keeps clicks working.
 */
export function useDragScroll<T extends HTMLElement>() {
  const ref = useRef<T>(null);
  useEffect(() => {
    const root = ref.current;
    if (!root) return;
    let start: { x: number; y: number; left: number; top: number; v: HTMLElement | null; id: number } | null = null;
    let panning = false;

    const down = (e: PointerEvent) => {
      const target = e.target as HTMLElement;
      const middle = e.button === 1;
      if (!middle && (e.button !== 0 || target.closest(INTERACTIVE))) return;
      if (middle) e.preventDefault();
      let v: HTMLElement | null = null;
      for (let el: HTMLElement | null = target; el && el !== root.parentElement; el = el.parentElement) {
        if (scrollsVertically(el)) {
          v = el;
          break;
        }
      }
      start = { x: e.clientX, y: e.clientY, left: root.scrollLeft, top: v?.scrollTop ?? 0, v, id: e.pointerId };
      panning = middle;
      if (panning) begin();
    };
    const begin = () => {
      panning = true;
      document.body.style.cursor = "grabbing";
      document.body.style.userSelect = "none";
    };
    const move = (e: PointerEvent) => {
      if (!start) return;
      const dx = e.clientX - start.x;
      const dy = e.clientY - start.y;
      if (!panning) {
        if (Math.hypot(dx, dy) < 5) return;
        begin();
      }
      root.scrollLeft = start.left - dx;
      if (start.v) start.v.scrollTop = start.top - dy;
    };
    const up = () => {
      if (panning) {
        document.body.style.cursor = "";
        document.body.style.userSelect = "";
        // Don't let the end of a pan count as a click on whatever is underneath.
        const swallow = (ev: MouseEvent) => {
          ev.stopPropagation();
          ev.preventDefault();
        };
        window.addEventListener("click", swallow, { capture: true, once: true });
        setTimeout(() => window.removeEventListener("click", swallow, { capture: true }), 0);
      }
      start = null;
      panning = false;
    };
    // Stop the browser's middle-click autoscroll.
    const aux = (e: MouseEvent) => e.button === 1 && e.preventDefault();
    root.addEventListener("pointerdown", down);
    root.addEventListener("mousedown", aux);
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
    window.addEventListener("pointercancel", up);
    return () => {
      root.removeEventListener("pointerdown", down);
      root.removeEventListener("mousedown", aux);
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      window.removeEventListener("pointercancel", up);
    };
  }, []);
  return ref;
}
