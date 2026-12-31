import { useCallback, useEffect, useMemo, useRef } from "react";
import { Box, Typography } from "@mui/material";
import type { EngineClient } from "../engine/client";
import type { ListKey } from "../core/generated/ListKey";
import type { ListSummary } from "../core/generated/ListSummary";
import type { ListView } from "../core/generated/ListView";
import type { StarredView } from "../core/generated/StarredView";
import type { TaskItem } from "../core/generated/TaskItem";
import { BoardDnd } from "../dnd/BoardDnd";
import { HeldProvider } from "../motion/HeldProvider";
import { useView } from "../state/EngineProvider";
import { usePrefs } from "../state/prefs";
import { useMoves } from "../state/useMoves";
import { useStable } from "../state/useStable";
import { ListCard, type ListMove } from "../tasks/ListCard";
import { localTz, todayYmd } from "../lib/dateLabels";
import { type ListName, listId } from "../lib/listKey";
import { AgendaPage } from "../agenda/AgendaPage";
import { SearchPage } from "../search/SearchPage";
import { takeDeletedHere } from "../menus/ListMenu";
import { useSnack } from "../tasks/Snackbar";
import { findList } from "./route";
import { navigate, type Route } from "./routes";

/** The page's one h1, for assistive tech only (Google's board has no visible heading). */
const hiddenSx = {
  position: "absolute",
  width: 1,
  height: 1,
  p: 0,
  m: -1,
  overflow: "hidden",
  clip: "rect(0 0 0 0)",
  whiteSpace: "nowrap",
  border: 0,
} as const;
const PageTitle = () => (
  <Typography component="h1" sx={hiddenSx}>
    Velvet
  </Typography>
);

/**
 * Google's board: one row of cards that never wraps. Cards share the width between 300 and 680 px (see `ListCard`);
 * once they reach 300 the board scrolls sideways. The row is at least as wide as the board, so few cards centre.
 * On a phone a card is nearly as wide as the screen and scrolls by itself, and a swipe goes to the next one, whose edge
 * shows.
 */
const boardSx = {
  position: "relative",
  flex: 1,
  minWidth: 0,
  overflow: "auto",
  scrollSnapType: { xs: "x mandatory", sm: "none" },
  display: "flex",
  alignItems: "flex-start",
} as const;
// Centred with auto margins rather than `justify-content: center`, which would push an overflowing first card past
// the left edge, out of scroll reach. The auto margins collapse to 0 once the row overflows.
const rowSx = {
  display: "flex",
  flex: "0 1 auto",
  minWidth: "100%",
  height: { xs: "100%", sm: "auto" },
  boxSizing: "border-box",
  alignItems: "flex-start",
  pl: { xs: "4px", sm: "16px" },
  pr: { xs: "4px", sm: "8px" },
  "& > :first-of-type": { ml: "auto" },
  "& > :last-of-type": { mr: "auto" },
} as const;

/** The lists as their cards need them, the same array until one is added, renamed, moved or deleted. */
const useListNames = (lists: ListSummary[]): ListName[] => useStable(lists.map(({ key, name }) => ({ key, name })));

/** One card per visible list, all from a single `allTasks` call. */
function AllBoard({ lists }: { lists: ListSummary[] }) {
  const [prefs] = usePrefs();
  const keys = useStable<ListKey[]>(
    lists
      .filter((l) => !prefs.hiddenLists.includes(listId(l.key)))
      .map((l) => l.key)
  );
  return <Cards lists={lists} keys={keys} />;
}

/**
 * A list's own page (`/list/<name>`): its full card, one wide card. The name matches ignoring case. A list renamed on its
 * page keeps it under the new name (`followRename` replaces the address, before the lists have the new name); one deleted
 * there goes to the board; one renamed or deleted on another device goes to the board saying so; a name that matches no
 * list on arrival shows the board with "List not found".
 */
function ListPage({ name, lists }: { name: string; lists: ListSummary[] }) {
  const snack = useSnack();
  const found = findList(lists, name);
  const keys = useStable<ListKey[]>(found ? [found.key] : []);
  // The list this page has shown, and its name then, to follow it through a rename.
  const shown = useRef<{ key: ListKey; name: string } | null>(null);
  useEffect(() => {
    if (found) {
      shown.current = { key: found.key, name: found.name };
      if (found.name !== name) navigate({ page: "list", name: found.name }, { replace: true });
      return;
    }
    const was = shown.current;
    const still = was === null ? undefined : lists.find((l) => listId(l.key) === listId(was.key));
    if (still) {
      // Renamed here: the address has the new name, the lists don't yet.
      if (still.name === was?.name) return;
      // My Tasks renamed elsewhere (its key isn't its name): the address takes the new name.
      navigate({ page: "list", name: still.name }, { replace: true });
      return;
    }
    // A named list's key is its name, so one renamed on another device looks deleted here too.
    if (was === null) snack("List not found");
    else if (!takeDeletedHere(was.key)) snack("This list was renamed or deleted on another device");
    navigate({ page: "board" }, { replace: true });
  }, [found, name, lists, snack]);
  if (!found)
    return (
      <Box component="main" sx={boardSx}>
        <PageTitle />
      </Box>
    );
  return <Cards lists={lists} keys={keys} page />;
}

/** The cards of `keys`, with dragging; `page`: the single-list page's one card. */
function Cards({ lists, keys, page = false }: { lists: ListSummary[]; keys: ListKey[]; page?: boolean }) {
  const names = useListNames(lists);
  const tz = localTz();
  const today = todayYmd(new Date(), tz);
  const fetchViews = useCallback(
    (c: EngineClient) =>
      c.call<ListView[]>({
        op: "allTasks",
        keys,
      }),
    [keys]
  );
  const { data: loaded } = useView(fetchViews);
  const listOrder = useMemo(() => names.map((l) => l.key), [names]);
  const { views: data, order, move } = useMoves(loaded, lists, listOrder);

  /** Keyboard list moves go to the neighbouring (or first/last) shown card's position in the full list order. */
  const moveList = useCallback(
    (key: ListKey, action: ListMove) => {
      const shown = order.filter((k) => keys.some((l) => listId(l) === listId(k)));
      const at = shown.findIndex((k) => listId(k) === listId(key));
      const target =
        action === "top"
          ? 0
          : action === "bottom"
            ? shown.length - 1
            : at + (action === "up" ? -1 : 1);
      if (at < 0 || target < 0 || target >= shown.length || target === at)
        return;
      const to = order.findIndex((k) => listId(k) === listId(shown[target]));
      if (to >= 0) void move({ MoveList: { list: key, to_index: to } });
    },
    [keys, order, move]
  );

  return (
    <Box component="main" sx={boardSx}>
      <PageTitle />
      <Box sx={rowSx}>
        {data && (
          <BoardDnd views={data} order={order} move={move}>
            {data.map((v) => (
              <ListCard
                key={listId(v.list.key)}
                title={v.list.name}
                addLabel="Add a task"
                list={v.list.key}
                open={v.open}
                completed={v.completed}
                lists={names}
                today={today}
                tz={tz}
                summary={v.list}
                page={page}
                onMoveList={page ? undefined : moveList}
                move={move}
              />
            ))}
          </BoardDnd>
        )}
      </Box>
    </Box>
  );
}

const NONE: TaskItem[] = [];

const fetchStarred = (c: EngineClient) => c.call<StarredView>({ op: "starred" });

/**
 * The single Starred card, in Starred's sort (with its date or deadline headings). The core's starred view is flat by
 * design (a starred subtask is a node of its own), so the card's count is the number of starred tasks it shows. No
 * completed section.
 */
function StarredBoard({ lists }: { lists: ListSummary[] }) {
  const { data } = useView(fetchStarred);
  const names = useListNames(lists);
  const tz = localTz();
  const open = data?.open;
  return (
    <Box component="main" sx={boardSx}>
      <PageTitle />
      <Box sx={rowSx}>
        {data && open && (
          <ListCard
            title="Starred"
            addLabel="Add a starred task"
            list="MyTasks"
            starred
            page
            starredSort={data.sort}
            open={open}
            completed={NONE}
            lists={names}
            today={todayYmd(new Date(), tz)}
            tz={tz}
          />
        )}
      </Box>
    </Box>
  );
}

export function Board({ route, lists }: { route: Route; lists: ListSummary[] | undefined }) {
  // One provider for every page, so a task completed on one is still kept when another shows.
  return (
    <HeldProvider>
      {route.page === "starred" ? (
        <StarredBoard lists={lists ?? []} />
      ) : !lists ? (
        <Box component="main" sx={boardSx}>
          <PageTitle />
        </Box>
      ) : route.page === "list" ? (
        <ListPage name={route.name} lists={lists} />
      ) : route.page === "search" || route.page === "agenda" ? (
        <Box component="main" sx={boardSx}>
          <PageTitle />
          <Box sx={rowSx}>{route.page === "search" ? <SearchPage text={route.text} filters={route.filters} lists={lists} /> : <AgendaPage lists={lists} />}</Box>
        </Box>
      ) : (
        <AllBoard lists={lists} />
      )}
    </HeldProvider>
  );
}
