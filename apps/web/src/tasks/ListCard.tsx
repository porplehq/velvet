import { memo, useEffect, useLayoutEffect, useMemo, useRef, useState, useSyncExternalStore, type ComponentProps, type KeyboardEvent, type RefObject } from "react";
import { useDroppable } from "@dnd-kit/core";
import { SortableContext, useSortable, verticalListSortingStrategy } from "@dnd-kit/sortable";
import { Box, ButtonBase, IconButton, Typography, useMediaQuery, type Theme } from "@mui/material";
import type { CommandOutput } from "../core/generated/CommandOutput";
import type { Heading } from "../core/generated/Heading";
import type { ListKey } from "../core/generated/ListKey";
import type { ListSummary } from "../core/generated/ListSummary";
import type { NewTask } from "../core/generated/NewTask";
import type { SortMode } from "../core/generated/SortMode";
import type { TaskItem } from "../core/generated/TaskItem";
import type { TaskNode } from "../core/generated/TaskNode";
import { Icon } from "../app/Icon";
import { useDragState } from "../dnd/DragState";
import { SortableRow } from "../dnd/SortableRow";
import { focusSidebar, requestFocus, useRestoreFocus } from "../keyboard/focus";
import { type ListName, listId } from "../lib/listKey";
import { keyMove } from "../lib/moves";
import { ListMenu, StarredMenu } from "../menus/ListMenu";
import { type Held, idsOf, withEdited, withHeld } from "../motion/held";
import { useHeldStore } from "../motion/HeldProvider";
import { useFlip } from "../motion/useFlip";
import { clearOpenRequest, useOpenRequest, type OpenRequest } from "../reminders/openTask";
import "../print.css";
import { viewsLoaded } from "../state/EngineProvider";
import type { RunMove } from "../state/useMoves";
import { useRun } from "../state/useRun";
import { CardSwitcher, CardTitleLink, followRename } from "./CardTitle";
import { CardScrolls } from "./cardScrolls";
import { CompletedSection } from "./CompletedSection";
import { DateHeading } from "./DateHeading";
import { EmptyState } from "./EmptyState";
import { TaskEditor, type EditorValues, type SaveHow } from "./TaskEditor";
import { useSaveEdit } from "./useSaveEdit";
import { type RowActions, TaskRow } from "./TaskRow";
import { rowHeight } from "./rowHeight";
import { type Entry, VirtualRows } from "./VirtualRows";

/** `parent` is set when adding a subtask under that task. */
type NewEditor = { kind: "new"; key: number; parent: string | null; /** The list chosen on the Starred card. */ list?: ListKey };
type Editing = NewEditor | { kind: "edit"; id: string } | null;

type CardEntry = Entry &
  ({ kind: "heading"; heading: Heading } | { kind: "new"; editor: NewEditor } | { kind: "task"; item: TaskItem; depth: 0 | 1; subtasks: number; hasSubtasks: boolean; /** Of its siblings. */ first: boolean });
const HEADING_HEIGHT = 34;
const EDITOR_HEIGHT = 220;

type Props = {
  title: string;
  addLabel: string;
  /** Where new tasks go. */
  list: ListKey;
  open: TaskNode[];
  completed: TaskItem[];
  /** The Starred card: new tasks are starred, and its empty state says so. */
  starred?: boolean;
  /** Every list, in order (for moving tasks between lists). */
  lists: ListName[];
  /** Today's date (YYYY-MM-DD) in `tz`: a new day draws the date labels again. */
  today: string;
  tz: string;
  /** This card's list, for its menu; absent on the Starred card, which has no list menu. */
  summary?: ListSummary;
  /** The single-list page (`/starred`, `/list/<name>`): the title switches between the pages, and the card doesn't move. */
  page?: boolean;
  /** Starred's sort, for its menu (the Starred card only). */
  starredSort?: SortMode;
  /** Keyboard list moves, decided by the board (it knows which cards are shown). */
  onMoveList?(key: ListKey, action: ListMove): void;
  /** Makes a move and shows it at once; none on the Starred card, whose tasks don't move. */
  move?: RunMove;
};

export type ListMove = "up" | "down" | "top" | "bottom";

/**
 * One list's card: the frame, which drag and drop draws again whenever anything on the board is added or dragged, around
 * the memoised content. Memoised itself, so every prop must keep its identity between draws.
 */
export const ListCard = memo(function ListCard(props: Props) {
  const { title, list, starred = false, summary, page = false } = props;
  const drag = useDragState();
  const cid = starred ? "starred" : listId(list);
  const card = useRef<HTMLElement | null>(null);
  const phone = useMediaQuery((t: Theme) => t.breakpoints.down("sm"));
  useRestoreFocus(`card:${cid}`, () => card.current?.querySelector<HTMLElement>("[data-card-header]") ?? null);

  const { setNodeRef: setSortRef, setActivatorNodeRef, listeners, isDragging, isOver: sortOver } = useSortable({ id: `card:${cid}`, disabled: !summary || page, data: { type: "card", card: cid, key: list, name: title } });
  const { setNodeRef: setDropRef, isOver: dropOver } = useDroppable({ id: `drop:${cid}`, disabled: !summary, data: { type: "cardDrop", card: cid } });
  const setCardRef = (el: HTMLElement | null) => {
    card.current = el;
    setSortRef(el);
    setDropRef(el);
  };
  const dropHint = drag.kind === "task" && drag.overCard === cid && drag.fromCard !== cid;

  return (
    <Box
      component="section"
      ref={setCardRef}
      aria-label={title}
      data-testid="list-card"
      data-drop-over={sortOver || dropOver ? "" : undefined}
      // The handle, or anywhere on the header but its buttons, picks the card up (as in Google Tasks). The card stays
      // where it is, faded, while a chip with its name follows the pointer (`ListDragFeedback`).
      onPointerDown={(e) => {
        const at = e.target as Element;
        if (summary && !page && at.closest("[data-card-header]") && !at.closest("button")) listeners?.onPointerDown?.(e);
      }}
      sx={(t) => ({
        position: "relative",
        // Google's card: shares the row's width between 300 and 680 px, all cards alike.
        // On a phone, one card at a time (see `Board`); a list's own page has the whole width.
        flex: { xs: page ? "1 1 100%" : "0 0 calc(100% - 28px)", sm: "1 1 680px" },
        minWidth: { xs: 0, sm: 300 },
        maxWidth: 680,
        scrollSnapAlign: { xs: "center", sm: "none" },
        // Each list keeps its own place, and a swipe finds the next one wherever this one is scrolled to: a browser
        // doesn't settle on a card that is out of sight above.
        ...(phone && { maxHeight: "calc(100% - 4px)", boxSizing: "border-box" }),
        mx: "4px",
        mb: "4px",
        bgcolor: t.custom.card,
        borderRadius: 3,
        pb: 1,
        overflow: phone ? "hidden auto" : "hidden",
        outline: dropHint ? "2px solid" : "none",
        outlineColor: "primary.main",
        opacity: isDragging ? 0.25 : 1,
        "&:hover .card-handle": { opacity: 1 },
      })}
    >
      {summary && !page && (
        <Box
          ref={setActivatorNodeRef}
          {...listeners}
          className="card-handle"
          data-testid="card-handle"
          title="Drag to reorder list"
          sx={{ position: "absolute", top: 0, left: "50%", ml: "-24px", width: 48, height: 16, display: "flex", alignItems: "center", justifyContent: "center", cursor: "grab", opacity: isDragging ? 1 : 0, color: "text.secondary", touchAction: "none" }}
        >
          <Icon name="drag_handle" size={18} />
        </Box>
      )}
      <CardScrolls value={phone}>
        <CardContent {...props} cid={cid} card={card} />
      </CardScrolls>
    </Box>
  );
});

type ContentProps = Props & { cid: string; card: RefObject<HTMLElement | null> };

/** The card's header, tasks and editors. */
const CardContent = memo(function CardContent({ title, addLabel, list, open, completed, starred = false, lists, today, tz, summary, page = false, starredSort, onMoveList, move, cid, card }: ContentProps) {
  const run = useRun();
  const saveChanges = useSaveEdit(lists);
  const [editing, setEditing] = useState<Editing>(null);
  // Editors left with Enter whose save isn't done, newest first. One whose save failed stays, with its text.
  const [left, setLeft] = useState<NewEditor[]>([]);
  const keySeq = useRef(1);
  const [roving, setRoving] = useState<string | null>(null);
  const drag = useDragState();
  const now = new Date();
  const myOrder = !starred && summary?.sort === "MyOrder";
  const rowsBox = useRef<HTMLElement | null>(null);
  const afterRows = useRef<HTMLElement | null>(null);

  // The rows drawn: `open` with the tasks just completed here kept in their places for a moment (`withHeld`), merged
  // with the rows drawn last time. `open` itself stays what the keyboard, the tab stop and the count go by.
  // Only the holds that touch this card's rows draw it again (`HeldStore.select`).
  const store = useHeldStore();
  // The task being edited stays too when it leaves the list (another device completed, moved or deleted it, or it isn't
  // starred any more): what was typed in it isn't lost.
  const [merged, setMerged] = useState(() => ({ open, held: store.get(), edited: null as string | null, rows: withHeld(store.lastRows.get(cid) ?? [], open, store.get()) }));
  const prevIds = useMemo(() => idsOf(merged.rows), [merged.rows]);
  const openIds = useMemo(() => idsOf(open), [open]);
  const selected = useRef<ReadonlyMap<string, Held>>(merged.held);
  const held = useSyncExternalStore(store.subscribe, () => (selected.current = store.select(prevIds, openIds, selected.current)));
  let rows = merged.rows;
  const edited = editing?.kind === "edit" ? editing.id : null;
  if (merged.open !== open || merged.held !== held || merged.edited !== edited) {
    rows = withHeld(merged.rows, open, withEdited(held, merged.rows, edited));
    setMerged({ open, held, edited, rows });
  }
  useLayoutEffect(() => {
    store.lastRows.set(cid, rows);
    store.seen(held, openIds);
  }, [store, cid, rows, held, openIds]);
  // The Completed section gets a held task (and the subtasks its copy shows) when the copy leaves.
  const done = useMemo(() => {
    if (held.size === 0) return completed;
    const copies = idsOf(rows);
    for (const id of openIds) copies.delete(id);
    return copies.size === 0 ? completed : completed.filter((c) => !copies.has(c.id));
  }, [completed, held, rows, openIds]);

  // Rows slide into place after a change; an editor opening or closing moves the rows below with its own timing. What
  // follows them (the empty text, Completed) and the card's end slide with them.
  useFlip(rowsBox, rows, [editing, left], afterRows);

  // A clicked reminder asks the card showing the task to open its editor (and scroll into view).
  const openRequest = useOpenRequest();
  const [handledRequest, setHandledRequest] = useState<OpenRequest | null>(null);
  const takesRequest = openRequest !== null && openRequest.list === cid && open.some((n) => n.task.id === openRequest.id || n.subtasks.some((x) => x.id === openRequest.id));
  if (takesRequest && openRequest !== handledRequest) {
    setHandledRequest(openRequest);
    setEditing({ kind: "edit", id: openRequest.id });
  }
  useEffect(() => {
    if (!openRequest || openRequest !== handledRequest) return;
    card.current?.querySelector("textarea[placeholder=Title]")?.scrollIntoView({ block: "nearest" });
    clearOpenRequest(openRequest);
  }, [openRequest, handledRequest, card]);

  // An editor left with the keyboard gives the focus to the task's row, in the draw that closes it.
  const editingNow = useRef(editing);
  const focusRow = useRef<string | null>(null);
  useLayoutEffect(() => {
    editingNow.current = editing;
    const id = focusRow.current;
    focusRow.current = null;
    // Focus that went elsewhere meanwhile stays there.
    if (id === null || editing !== null || document.activeElement !== document.body) return;
    // Not from `card`, which is null here when the whole card is drawn again.
    rowsBox.current?.querySelector<HTMLElement>(`[data-focus-row][data-task-id="${id}"]`)?.focus();
  }, [editing]);

  const openNew = (parent: string | null) => setEditing({ kind: "new", key: keySeq.current++, parent });

  // A save that finishes after the user moved on to another editor must not close that one.
  const closeIf = (same: (e: NonNullable<Editing>) => boolean, row: string | null) => {
    const cur = editingNow.current;
    const focused = document.activeElement?.closest("[data-testid=task-editor]");
    // A click outside has taken the focus out of the editor already.
    if (row !== null && cur && same(cur) && focused && rowsBox.current?.contains(focused)) {
      focusRow.current = row;
      setRoving(row); // the row is drawn even when scrolled away
    }
    setEditing((cur) => (cur && same(cur) ? null : cur));
  };
  /** Replaces the editor that was just saved with `next`, unless the user opened another meanwhile. */
  const replaceIf = (same: (e: NonNullable<Editing>) => boolean, next: Editing) => setEditing((cur) => (cur && same(cur) ? next : cur));

  const leave = (key: number) => setLeft((l) => l.filter((e) => e.key !== key));

  const taskOf = (parent: string | null, v: EditorValues): NewTask => ({ list: v.list ?? list, parent, title: v.title, details: v.details, when: v.when, deadline: v.deadline, starred: v.starred, repeat: v.repeat, nag: v.nag ?? undefined, priority: v.priority ?? undefined, tags: v.tags });

  const saveNew = async (parent: string | null, key: number, v: EditorValues, how: SaveHow, id: string | undefined): Promise<boolean> => {
    if (how === "chain") {
      // The next editor opens now, not after the save (which waits for a sync in progress): typing goes on meanwhile.
      setLeft((l) => (l.some((e) => e.key === key) ? l : [{ kind: "new", key, parent }, ...l]));
      // The next task goes to the same list until another is chosen.
      if (editing?.kind === "new" && editing.key !== key) {
        // A failed one tried again while the next editor is already open.
        const titles = card.current?.querySelectorAll<HTMLElement>("textarea[placeholder=Title]") ?? [];
        [...titles].find((el) => el !== document.activeElement)?.focus();
      } else setEditing({ kind: "new", key: keySeq.current++, parent, list: v.list ?? undefined });
    }
    const out = await run<CommandOutput>({ AddTask: taskOf(parent, v) }, undefined, id);
    if (out === undefined) return false;
    await viewsLoaded(); // what was typed stays in view until the task's own row is there
    const created = typeof out === "object" && "Task" in out ? out.Task : null;
    const justSaved = (e: NonNullable<Editing>) => e.kind === "new" && e.key === key;
    leave(key);
    if (how === "subtask") {
      const next: Editing = { kind: "new", key: keySeq.current++, parent: parent === null && created !== null ? created : parent };
      setEditing((cur) => (cur === null || justSaved(cur) ? next : cur));
    } else if (how === "close") closeIf(justSaved, created);
    return true;
  };

  const saveEdit = async (item: TaskItem, v: EditorValues, base: EditorValues, how: SaveHow): Promise<boolean> => {
    const saved = await saveChanges(item, v, base);
    if (saved === "failed") return false;
    await viewsLoaded(); // closed sooner, the row would show the old values for a moment
    const justSaved = (e: NonNullable<Editing>) => e.kind === "edit" && e.id === item.id;
    if (how === "subtask" && item.parent === null && saved !== "gone") replaceIf(justSaved, { kind: "new", key: keySeq.current++, parent: item.id });
    else closeIf(justSaved, item.id);
    return true;
  };

  // Where a row can move depends on the rows around it: read when a key is pressed, so a change to them doesn't change `actions`.
  const openNow = useRef(open);
  useLayoutEffect(() => {
    openNow.current = open;
  }, [open]);
  const actions = useMemo<RowActions>(
    () => ({
      edit: (id) => setEditing({ kind: "edit", id }),
      addSubtask: (id) => setEditing({ kind: "new", key: keySeq.current++, parent: id }),
      focused: setRoving,
      move: starred
        ? undefined
        : (id, action) => {
            if (!myOrder || !move) return; // like dragging, keyboard moves only apply in My order
            const to = keyMove(openNow.current, id, action);
            if (!to) return;
            requestFocus(id);
            void move({ MoveTask: { id, to } });
          },
    }),
    [starred, myOrder, move],
  );

  const onHeaderKey = (e: KeyboardEvent<HTMLElement>) => {
    if (e.target !== e.currentTarget || e.nativeEvent.isComposing) return;
    const mod = e.ctrlKey || e.metaKey;
    if (mod && !e.altKey && (e.key === "ArrowUp" || e.key === "ArrowDown")) {
      e.preventDefault();
      requestFocus(`card:${cid}`);
      onMoveList?.(list, e.key === "ArrowUp" ? (e.shiftKey ? "top" : "up") : e.shiftKey ? "bottom" : "down");
    } else if (mod && !e.altKey && !e.shiftKey && e.key.toLowerCase() === "p") {
      e.preventDefault();
      print();
    } else if (!mod && !e.altKey) {
      if (e.key === "Enter") {
        e.preventDefault();
        openNew(null);
      } else if (e.key === "ArrowRight") {
        e.preventDefault();
        card.current?.querySelector<HTMLElement>("[data-focus-row]")?.focus();
      } else if (e.key === "ArrowLeft") {
        e.preventDefault();
        focusSidebar();
      } else if (e.key === "." || e.key.toLowerCase() === "v") {
        e.preventDefault();
        card.current?.querySelector<HTMLElement>("[aria-label='List options']")?.click();
      }
    }
  };

  /** Prints this card only: print.css shows just the card marked `data-printing`. */
  const print = () => {
    const el = card.current;
    if (!el) return;
    document.querySelectorAll("[data-printing]").forEach((n) => n.removeAttribute("data-printing"));
    el.setAttribute("data-printing", "");
    window.addEventListener("afterprint", () => el.removeAttribute("data-printing"), { once: true });
    window.print();
  };

  // The row that is the tab stop: the last one focused, else the first.
  const ids = open.flatMap((n) => [n.task.id, ...n.subtasks.map((x) => x.id)]);
  const tabStopId = roving !== null && ids.includes(roving) ? roving : ids[0];
  // While a task is dragged its subtasks travel with it: they are hidden and not part of the sort.
  const dragged = drag.kind === "task" ? drag.activeId : null;
  const shown = (node: TaskNode) => (node.task.id === dragged ? [] : node.subtasks);
  const editingId = editing?.kind === "edit" ? editing.id : null;
  // The same array while its ids are: a new one makes every row's `useSortable` draw again (a hold ending, an editor opening).
  const sortIds = useMemo(() => open.flatMap((n) => [n.task.id, ...(n.task.id === dragged ? [] : n.subtasks.map((x) => x.id))]).filter((id) => id !== editingId), [open, dragged, editingId]);

  const newEditors = (parent: string | null): CardEntry[] =>
    [...(editing?.kind === "new" ? [editing] : []), ...left].filter((e) => e.parent === parent).map((editor) => ({ key: `new-${editor.key}`, estimate: EDITOR_HEIGHT, kind: "new", editor }));
  const taskEntry = (item: TaskItem, depth: 0 | 1, subtasks: number, hasSubtasks: boolean, first: boolean): CardEntry => ({ key: item.id, estimate: rowHeight(item), kind: "task", item, depth, subtasks, hasSubtasks, first });
  // One flat list, so that a row keeps its state and focus when it changes depth, and an editor its text when it moves
  // from `editing` to `left`.
  const entries: CardEntry[] = [
    ...newEditors(null),
    ...rows.flatMap((node, i) => [
      ...(node.heading !== null ? [{ key: `heading:${JSON.stringify(node.heading)}`, estimate: HEADING_HEIGHT, kind: "heading" as const, heading: node.heading }] : []),
      // The core's counts, not the subtasks shown under it (Starred shows none; waiting ones and ones in other lists are
      // left out): every open subtask completing it completes, and any not deleted (completed too) blocks Repeat.
      taskEntry(node.task, 0, node.open_subtasks, node.has_subtasks, i === 0),
      ...newEditors(node.task.id),
      ...shown(node).map((s, j) => taskEntry(s, 1, 0, false, j === 0)),
    ]),
  ];
  // Drawn even when scrolled away: what is edited or dragged, the tab stop with its neighbours (the arrow keys go there),
  // and the first and last tasks (Home and End).
  const tabAt = ids.indexOf(tabStopId);
  const keep = [ids[0], ids[ids.length - 1], ids[tabAt - 1], tabStopId, ids[tabAt + 1], dragged, editingId, ...entries.flatMap((e) => (e.kind === "new" ? [e.key] : []))].filter((id) => id != null);

  const renderEntry = (e: CardEntry) => {
    if (e.kind === "heading") return <DateHeading heading={e.heading} now={now} tz={tz} />;
    if (e.kind === "new") {
      const { key, parent, list: chosen } = e.editor;
      return (
        <TaskEditor
          isSubtask={parent !== null}
          starred={starred && parent === null}
          pick={starred && parent === null ? { lists, first: chosen ?? list } : undefined}
          now={now}
          tz={tz}
          newTask={(v) => taskOf(parent, v)}
          onSave={(v, how, _base, id) => saveNew(parent, key, v, how, id)}
          onCancel={() => {
            leave(key);
            closeIf((x) => x.kind === "new" && x.key === key, parent ?? tabStopId ?? null);
          }}
        />
      );
    }
    const { item, depth, subtasks, hasSubtasks, first } = e;
    if (editingId === item.id)
      return <TaskEditor initial={item} isSubtask={depth === 1} pick={{ lists, first: item.list }} hasSubtasks={hasSubtasks} now={now} tz={tz} onSave={(v, how, base) => saveEdit(item, v, base, how)} onCancel={() => closeIf((x) => x.kind === "edit" && x.id === item.id, item.id)} />;
    return (
      <Row
        item={item}
        depth={depth}
        today={today}
        tz={tz}
        subtaskCount={subtasks}
        lists={lists}
        // Google hides "Move to top" under any sort but My order (the keyboard path guards with `myOrder` too).
        canMoveTop={myOrder && !first}
        tabStop={item.id === tabStopId}
        actions={actions}
        card={starred ? null : cid}
        draggable={myOrder}
      />
    );
  };

  const empty = rows.length === 0 ? (done.length > 0 ? "done" : starred ? "starred" : "empty") : null;

  return (
    <>
      <Box
        data-card-header
        tabIndex={0}
        onKeyDown={onHeaderKey}
        sx={{ display: "flex", alignItems: "center", pl: 2, pr: 0.5, height: 52, outline: "none", "&:focus-visible": { outline: "2px solid", outlineColor: "primary.main", outlineOffset: -2 } }}
      >
        <Typography component="h2" data-testid={page ? undefined : "card-title"} sx={{ flex: 1, fontSize: 16, minWidth: 0, overflowWrap: "anywhere" }}>
          {page ? <CardSwitcher title={title} lists={lists} current={starred ? null : list} /> : summary ? <CardTitleLink name={title} /> : title}
        </Typography>
        {summary ? (
          <ListMenu list={summary} index={lists.findIndex((l) => listId(l.key) === listId(summary.key))} completedCount={completed.length} onPrint={print} onRenamed={page ? followRename : undefined} />
        ) : starredSort ? (
          <StarredMenu sort={starredSort} />
        ) : (
          <IconButton aria-label="List options" disabled>
            <Icon name="more_vert" />
          </IconButton>
        )}
      </Box>
      <ButtonBase
        data-add-task
        onClick={() => openNew(null)}
        sx={{ mx: 1, px: 1.5, height: 40, gap: 1.5, borderRadius: 5, justifyContent: "flex-start", color: "primary.main", fontSize: 14, width: "calc(100% - 16px)", "&:hover": { bgcolor: "action.hover" } }}
      >
        <Icon name="add_task" size={20} />
        {addLabel}
      </ButtonBase>
      <SortableContext items={sortIds} strategy={verticalListSortingStrategy}>
        <VirtualRows boxRef={rowsBox} label={`${title}, ${open.length} ${open.length === 1 ? "task" : "tasks"}`} entries={entries} keep={keep} render={renderEntry} />
      </SortableContext>
      <Box ref={afterRows}>
        {empty && <EmptyState kind={empty} />}
        <CompletedSection items={done} today={today} tz={tz} />
      </Box>
    </>
  );
});

/**
 * One row, sortable on a list's card (`card`). Memoised, so a card drawn again draws only the rows that changed (a hold
 * ending draws none). A held copy (`withHeld`) isn't sortable: it is neither dragged nor dropped on, and its leaving
 * doesn't change drag and drop's rows, which would draw every row of the board again.
 */
const Row = memo(function Row({ card, draggable, ...props }: Omit<ComponentProps<typeof TaskRow>, "held"> & { card: string | null; draggable: boolean }) {
  const held = props.item.completed;
  const row = <TaskRow {...props} held={held} />;
  return card === null || held ? (
    row
  ) : (
    <SortableRow id={props.item.id} card={card} depth={props.depth} draggable={draggable}>
      {row}
    </SortableRow>
  );
});
