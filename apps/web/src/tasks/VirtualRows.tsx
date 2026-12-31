import { startTransition, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, useContext, type ReactNode, type RefObject } from "react";
import { flushSync } from "react-dom";
import { defaultRangeExtractor, elementScroll, observeElementOffset, useVirtualizer, type Range } from "@tanstack/react-virtual";
import { Box } from "@mui/material";
import { CardScrolls } from "./cardScrolls";

/** A row of a card: `key` is its own for as long as it lives; `estimate` its likely height (px) until it has been drawn. */
export type Entry = { key: string; estimate: number };

/** Rows drawn above and below those on screen: enough that scrolling and keys find them there. */
const OVERSCAN = 20;

/**
 * Browsers that keep what is on screen in place themselves when a row above turns out taller than estimated. WebKit says
 * it does, and does on a plain page, but not here (27.2): there the virtualizer moves the scroll position instead.
 */
const ANCHORS = typeof CSS !== "undefined" && CSS.supports("overflow-anchor", "auto") && !(/AppleWebKit/.test(navigator.userAgent) && !/Chrome|Chromium/.test(navigator.userAgent));
const NONE: readonly string[] = [];

type Props<E extends Entry> = {
  entries: readonly E[];
  /** Keys of rows drawn wherever the list is scrolled to (one with focus, being edited or dragged). */
  keep?: readonly string[];
  render(entry: E): ReactNode;
  label: string;
  boxRef?: RefObject<HTMLElement | null>;
};

/**
 * A list that draws only the rows near the screen, in normal flow, with empty space where the others go. The board
 * (`main`) scrolls, several lists at a time, or on a phone the card (`CardScrolls`). Printing draws every row.
 */
export function VirtualRows<E extends Entry>({ entries, keep = NONE, render, label, boxRef }: Props<E>) {
  const own = useRef<HTMLElement | null>(null);
  const box = boxRef ?? own;
  const cardScrolls = useContext(CardScrolls);
  const scroller = useCallback(() => box.current?.closest<HTMLElement>(cardScrolls ? "[data-testid=list-card]" : "main") ?? null, [box, cardScrolls]);
  /** How far down the scroller's content the list starts. */
  const [margin, setMargin] = useState(0);
  const [printing, setPrinting] = useState(false);
  // The first draw has only the rows on screen: All tasks draws every list at once. The others follow right after it.
  const [drawn, setDrawn] = useState(false);
  useEffect(() => {
    const frame = requestAnimationFrame(() => startTransition(() => setDrawn(true)));
    return () => cancelAnimationFrame(frame);
  }, []);

  const kept = useMemo(() => {
    const keys = new Set(keep);
    return entries.flatMap((e, i) => (keys.has(e.key) ? [i] : []));
  }, [entries, keep]);
  const rangeExtractor = useCallback((range: Range) => [...new Set([...defaultRangeExtractor(range), ...kept])].sort((a, b) => a - b), [kept]);

  // eslint-disable-next-line react-hooks/incompatible-library -- about React Compiler, which the app doesn't use
  const virtualizer = useVirtualizer<HTMLElement, HTMLElement>({
    count: entries.length,
    getItemKey: useCallback((i: number) => entries[i]!.key, [entries]),
    estimateSize: (i) => entries[i]!.estimate,
    getScrollElement: scroller,
    initialRect: { width: 0, height: window.innerHeight },
    overscan: drawn ? OVERSCAN : 0,
    scrollMargin: margin,
    rangeExtractor,
    // A list can appear on a board that is already scrolled: take its position, rather than set it to this list's.
    observeElementOffset: (v, cb) => {
      if (v.scrollElement) cb(v.scrollElement.scrollTop, false);
      return observeElementOffset(v, cb);
    },
    // Only to keep rows in place, which such a browser does itself.
    scrollToFn: ANCHORS ? () => {} : elementScroll,
  });
  /** The rows that have been on the page for a frame: new ones are measured after the draw that adds them. */
  const seen = useRef<ReadonlySet<unknown>>(new Set());
  useLayoutEffect(() => {
    if (ANCHORS) return;
    const keys = new Set(virtualizer.getVirtualItems().map((v) => v.key));
    requestAnimationFrame(() => requestAnimationFrame(() => (seen.current = keys)));
  });
  useLayoutEffect(() => {
    if (ANCHORS) {
      virtualizer.shouldAdjustScrollPositionOnItemSizeChange = () => false;
      return;
    }
    const board = scroller();
    if (board) board.style.overflowAnchor = "none"; // not both
    // What stays in place: the first row on screen that was there before, else the top of the screen. Found once for the
    // rows measured together.
    let first: number | null | undefined;
    virtualizer.shouldAdjustScrollPositionOnItemSizeChange = (item, _, v) => {
      const top = v.scrollOffset ?? 0;
      if (first === undefined) {
        first = v.getVirtualItems().find((r) => seen.current.has(r.key) && r.end > top && r.start < top + (v.scrollRect?.height ?? 0))?.index ?? null;
        queueMicrotask(() => (first = undefined));
      }
      return first === null ? item.start < top : item.index < first;
    };
  }, [virtualizer, scroller]);

  // What is above the list in its card changes the card's height too (a title that wraps, the rows above Completed).
  useEffect(() => {
    const el = box.current;
    const board = scroller();
    const card = el?.closest("[data-testid=list-card]");
    if (!el || !board || !card) return;
    const ro = new ResizeObserver(() => setMargin(Math.round(el.getBoundingClientRect().top - board.getBoundingClientRect().top + board.scrollTop)));
    ro.observe(card);
    // A card that scrolls can keep its height when what is in it grows.
    if (card === board) for (const part of card.children) ro.observe(part);
    return () => ro.disconnect();
  }, [box, scroller]);

  useEffect(() => {
    // At once: the browser takes the page as it is when the event ends.
    const before = () => flushSync(() => setPrinting(true));
    const after = () => setPrinting(false);
    window.addEventListener("beforeprint", before);
    window.addEventListener("afterprint", after);
    return () => {
      window.removeEventListener("beforeprint", before);
      window.removeEventListener("afterprint", after);
    };
  }, []);

  const rows: ReactNode[] = [];
  const row = (i: number) => (
    <div key={entries[i]!.key} data-index={i} ref={virtualizer.measureElement}>
      {render(entries[i]!)}
    </div>
  );
  if (printing) entries.forEach((_, i) => rows.push(row(i)));
  else {
    // Never what the browser keeps in place: the rows drawn in it are.
    const space = (key: string, height: number) => height > 0 && rows.push(<div key={key} aria-hidden style={{ height, overflowAnchor: "none" }} />);
    let end = margin;
    let last = -1;
    for (const v of virtualizer.getVirtualItems()) {
      if (v.index > last + 1) space(`space:${last}`, v.start - end);
      rows.push(row(v.index));
      end = v.end;
      last = v.index;
    }
    if (last < entries.length - 1) space("space:end", virtualizer.getTotalSize() + margin - end);
  }
  return (
    <Box ref={box} role="list" aria-label={label}>
      {rows}
    </Box>
  );
}
