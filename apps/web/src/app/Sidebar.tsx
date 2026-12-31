import { useRef, useState } from "react";
import { DndContext, PointerSensor, useDraggable, useSensor, useSensors, type DragEndEvent } from "@dnd-kit/core";
import { Box, ButtonBase, Checkbox, IconButton, Typography, type Theme } from "@mui/material";
import type { ListKey } from "../core/generated/ListKey";
import type { ListSummary } from "../core/generated/ListSummary";
import { ListDragFeedback, pointerGap } from "../dnd/ListDragFeedback";
import { listDropIndex } from "../dnd/listDrop";
import { listId } from "../lib/listKey";
import { moveKey } from "../lib/moves";
import { usePrefs } from "../state/prefs";
import { useRun } from "../state/useRun";
import { Icon } from "./Icon";
import { findList } from "./route";
import { RouteLink, navigate, useRoute, type Route } from "./routes";

export { listId };

const rowSx = {
  display: "flex",
  alignItems: "center",
  gap: 1.5,
  height: 36,
  pl: 1.5,
  pr: 1.5,
  borderRadius: 18,
  textDecoration: "none",
  color: "text.primary",
  fontSize: 14,
  width: "calc(100% - 8px)",
  textAlign: "left",
  "&:hover": { bgcolor: "action.hover" },
} as const;

/** A row's look when it is the page shown. */
const selectedSx = (t: Theme) => ({ bgcolor: t.custom.navSelected, color: t.custom.navSelectedText, "&:hover": { bgcolor: t.custom.navSelected } });

function NavItem({ to, icon, label, current }: { to: Route; icon: string; label: string; current: Route }) {
  const selected = current.page === to.page;
  return (
    <Box
      component={RouteLink}
      to={to}
      aria-current={selected ? "page" : undefined}
      sx={(t) => ({
        ...rowSx,
        ...(selected ? selectedSx(t) : {}),
      })}
    >
      <Icon name={icon} size={20} />
      {label}
    </Box>
  );
}

const sideName = (d: Record<string, unknown> | undefined) => (d?.type === "sideList" ? String(d.name) : null);

/**
 * The lists, each with its checkbox (shown on the board or not). A list is dragged to another place as the board's cards
 * are (`ListDragFeedback`); the new order shows at once, before the core has it.
 */
function SidebarLists({ lists, hidden, current, toggle, open }: { lists: ListSummary[]; hidden: string[]; /** The `listId` of the list whose page shows. */ current: string | null; toggle(key: ListKey): void; /** Opens the list's page: what a tap on its row does on a phone. */ open?(name: string): void }) {
  const run = useRun();
  const box = useRef<HTMLElement | null>(null);
  const sensors = useSensors(useSensor(PointerSensor, { activationConstraint: { distance: 5 } }));
  // A move's order, until the lists it was made on are replaced by the core's next answer.
  const [moved, setMoved] = useState<{ from: ListSummary[]; order: ListSummary[] } | null>(null);
  const shown = moved?.from === lists ? moved.order : lists;
  const rows = () => [...(box.current?.querySelectorAll<HTMLElement>("[role=listitem]") ?? [])];

  const onDragEnd = ({ active }: DragEndEvent) => {
    const d = active.data.current;
    if (d?.type !== "sideList") return;
    const keys = shown.map((l) => l.key);
    const to = listDropIndex(keys, keys, d.key as ListKey, pointerGap(rows(), "y"));
    if (to === null) return;
    const at = new Map(shown.map((l) => [listId(l.key), l]));
    setMoved({ from: lists, order: moveKey(keys, d.key as ListKey, to).map((k) => at.get(listId(k))!) });
    void run({ MoveList: { list: d.key as ListKey, to_index: to } }).then((out) => {
      if (out === undefined) setMoved(null);
    });
  };

  return (
    // The click a drop's release makes doesn't tick or untick a list: dnd-kit stops every click for 50 ms after a drag.
    <DndContext sensors={sensors} onDragEnd={onDragEnd}>
      <Box ref={box} role="list" aria-label="Lists">
        {shown.map((l) => (
          <SidebarList key={listId(l.key)} list={l} shown={!hidden.includes(listId(l.key))} current={listId(l.key) === current} toggle={toggle} open={open} />
        ))}
      </Box>
      <ListDragFeedback nameOf={sideName} boxes={rows} bounds={() => box.current?.getBoundingClientRect() ?? null} axis="y" />
    </DndContext>
  );
}

/** `current`: the list's own page is shown, so the row looks as the current page's link does. A click still ticks it, unless there is `open`. */
function SidebarList({ list: l, shown, current, toggle, open }: { list: ListSummary; shown: boolean; current: boolean; toggle(key: ListKey): void; open?(name: string): void }) {
  // Not dnd-kit's `attributes`: the row keeps its role and tab order.
  const { setNodeRef, listeners, isDragging } = useDraggable({ id: `side:${listId(l.key)}`, data: { type: "sideList", key: l.key, name: l.name } });
  return (
    <Box
      ref={setNodeRef}
      {...listeners}
      role="listitem"
      onClick={() => (open ? open(l.name) : toggle(l.key))}
      aria-current={current ? "page" : undefined}
      sx={(t) => ({ ...rowSx, pl: 0.5, cursor: "pointer", gap: 0.5, opacity: isDragging ? 0.25 : 1, ...(current ? selectedSx(t) : {}) })}
    >
      <Checkbox
        size="small"
        checked={shown}
        sx={(t) => ({ color: "text.secondary", "&.Mui-checked": { color: t.custom.neutralCheck } })}
        tabIndex={0}
        slotProps={{ input: { "aria-label": l.name } }}
        onClick={(e) => e.stopPropagation()}
        onChange={() => toggle(l.key)}
      />
      <Box component="span" sx={{ flex: 1, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
        {l.name}
      </Box>
      <Box component="span" data-testid="open-count" sx={{ color: "text.secondary", fontSize: 12 }}>
        {l.open_count > 0 ? l.open_count : ""}
      </Box>
    </Box>
  );
}

type SidebarProps = {
  lists: ListSummary[] | undefined;
  /** Drawn over the page, which it goes back to (`onLeave`) once something in it is chosen. A tap on a list opens its page. */
  phone: boolean;
  onLeave(): void;
  onCreate(): void;
  onNewList(): void;
  onEditTags(): void;
};

export function Sidebar({ lists, phone, onLeave, onCreate, onNewList, onEditTags }: SidebarProps) {
  const route = useRoute();
  const [prefs, setPrefs] = usePrefs();
  const toggle = (key: ListKey) => {
    const id = listId(key);
    const hidden = prefs.hiddenLists.includes(id) ? prefs.hiddenLists.filter((h) => h !== id) : [...prefs.hiddenLists, id];
    setPrefs({ hiddenLists: hidden });
  };
  // The list a list's page shows, matched as the page matches it.
  const found = route.page === "list" && lists ? findList(lists, route.name) : undefined;
  const currentList = found ? listId(found.key) : null;

  const leaveTo = (go: () => void) => () => {
    onLeave();
    go();
  };
  const openList = (name: string) => leaveTo(() => navigate({ page: "list", name }))();

  return (
    <Box
      component="nav"
      aria-label="Sidebar"
      // A link to the page already shown goes back to it too.
      onClick={(e) => {
        if ((e.target as Element).closest("a")) onLeave();
      }}
      sx={{ width: 256, flexShrink: 0, pl: 1, pr: 1, pt: 0.5, overflowY: "auto" }}
    >
      <ButtonBase
        onClick={leaveTo(onCreate)}
        sx={(t) => ({
          width: 116,
          height: 56,
          mt: 1,
          mb: 2,
          gap: 1,
          borderRadius: "16px",
          bgcolor: t.custom.createButton,
          fontSize: 14,
          fontWeight: 500,
          color: "text.primary",
          boxShadow: 1,
        })}
      >
        <Icon name="add" />
        Create
      </ButtonBase>
      <NavItem to={{ page: "board" }} icon="task_alt" label="All tasks" current={route} />
      <NavItem to={{ page: "starred" }} icon="star" label="Starred" current={route} />
      <NavItem to={{ page: "agenda" }} icon="calendar_today" label="Agenda" current={route} />

      <Box sx={{ display: "flex", alignItems: "center", pl: 1.5, mt: 2, height: 32 }}>
        <Typography component="h2" sx={{ flex: 1, fontSize: 12, color: "text.secondary" }}>
          Lists
        </Typography>
        <IconButton
          size="small"
          aria-label="Toggle collapsing lists"
          aria-expanded={prefs.listsOpen}
          onClick={() => setPrefs({ listsOpen: !prefs.listsOpen })}
        >
          <Icon name={prefs.listsOpen ? "expand_less" : "expand_more"} size={20} />
        </IconButton>
      </Box>

      {prefs.listsOpen && lists && <SidebarLists lists={lists} hidden={prefs.hiddenLists} current={currentList} toggle={toggle} open={phone ? openList : undefined} />}

      <ButtonBase onClick={leaveTo(onNewList)} sx={{ ...rowSx, justifyContent: "flex-start", mt: 0.5, color: "text.primary" }}>
        <Icon name="add" size={20} />
        Create new list
      </ButtonBase>
      <ButtonBase onClick={leaveTo(onEditTags)} sx={{ ...rowSx, justifyContent: "flex-start", color: "text.primary" }}>
        <Icon name="tag" size={20} />
        Edit tags
      </ButtonBase>

    </Box>
  );
}
