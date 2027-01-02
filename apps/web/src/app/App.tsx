import { useCallback, useMemo, useRef, useState } from "react";
import { Alert, Box, Button, CssBaseline, Drawer, ThemeProvider, useMediaQuery, type Theme } from "@mui/material";
import { AdapterDayjs } from "@mui/x-date-pickers/AdapterDayjs";
import { LocalizationProvider } from "@mui/x-date-pickers/LocalizationProvider";
import type { EngineClient } from "../engine/client";
import type { ListSummary } from "../core/generated/ListSummary";
import { CreateDialog } from "../dialogs/CreateDialog";
import { EditTagsDialog } from "../dialogs/EditTagsDialog";
import { ListNameDialog } from "../dialogs/ListNameDialog";
import { Reminders } from "../reminders/Reminders";
import { Welcome } from "../onboarding/Welcome";
import { LinkPage } from "../account/LinkPage";
import { ImportDialog, OpenImportContext } from "../settings/ImportDialog";
import { SettingsDialog } from "../settings/SettingsDialog";
import { useDeviceMode } from "../state/useDeviceMode";
import { GlobalShortcuts } from "../keyboard/GlobalShortcuts";
import { ShortcutsDialog } from "../keyboard/ShortcutsDialog";
import { localTz } from "../lib/dateLabels";
import { useEngine, useEngineError, useNotices, useView } from "../state/EngineProvider";
import type { Notice } from "../engine/rpc";
import { changesReport } from "../engine/signin";
import { KEY_ADOPTED } from "../account/KeyPanel";
import { usePrefs } from "../state/prefs";
import { useServerVersion } from "../state/useServerVersion";
import { makeTheme } from "../theme";
import { SnackProvider, useHideUndo, useSnack } from "../tasks/Snackbar";
import { Board } from "./Board";
import { Sidebar } from "./Sidebar";
import { TopBar } from "./TopBar";
import { useUpdated } from "./updated";
import { useRoute, type Route } from "./routes";
import { type HashRoute, useHashRoute } from "./hashRoute";

const fetchLists = (c: EngineClient) => c.call<ListSummary[]>({ op: "lists" });

export function App() {
  const [prefs, setPrefs] = usePrefs();
  const systemDark = useMediaQuery("(prefers-color-scheme: dark)");
  const mode = prefs.theme === "system" ? (systemDark ? "dark" : "light") : prefs.theme;
  // Kept: a new one has every styled component work out its styles again.
  const theme = useMemo(() => makeTheme(mode), [mode]);

  return (
    <ThemeProvider theme={theme}>
      <CssBaseline />
      <LocalizationProvider dateAdapter={AdapterDayjs}>
        <SnackProvider>
          <Gate sidebarOpen={prefs.sidebarOpen} onMenu={() => setPrefs({ sidebarOpen: !prefs.sidebarOpen })} />
        </SnackProvider>
      </LocalizationProvider>
    </ThemeProvider>
  );
}

/** An emailed link's page first; then the board once this device is local or synced, the welcome screen until then. */
function Gate({ sidebarOpen, onMenu }: { sidebarOpen: boolean; onMenu: () => void }) {
  const { mode, error, refresh } = useDeviceMode();
  const hashLink = useHashRoute();
  // The link page opened, kept here: a page whose token was used drops the hash (so a reload doesn't send it again)
  // and stays until Continue.
  const [link, setLink] = useState<HashRoute | null>(null);
  const [seen, setSeen] = useState<string | null>(null);
  const hashKey = hashLink === null ? null : JSON.stringify(hashLink);
  if (hashKey !== seen) {
    setSeen(hashKey);
    if (hashLink !== null) setLink(hashLink);
  }
  const failure = useEngineError() ?? error;
  // A sign-in on the welcome screen can store the account before its last step (signup waiting for the address to be
  // confirmed): the welcome screen stays until the person goes on.
  const [signingIn, setSigningIn] = useState(false);
  if (link !== null && failure === null) {
    return (
      <LinkPage
        route={link}
        mode={mode}
        onLeave={() => {
          setLink(null);
          refresh();
        }}
      />
    );
  }
  if (signingIn && mode !== undefined) {
    return (
      <Welcome
        onSigningIn={setSigningIn}
        onPaired={() => {
          setSigningIn(false);
          refresh();
        }}
      />
    );
  }
  if (mode === undefined) return failure ? <Alert severity="error">{failure.message}</Alert> : null;
  if (mode === "welcome") return <Welcome onSigningIn={setSigningIn} onPaired={refresh} />;
  return <Shell sidebarOpen={sidebarOpen} onMenu={onMenu} />;
}

/**
 * Says how many of this device's changes a sync added onto, or left out of, a replaced key's history (a Rejoin chosen in Settings, or
 * a key replacement settled in the background), and that a pending key replacement turned out to have gone through
 * (settled by a sync or by Cancel).
 */
function useChangesAddedNotice() {
  const snack = useSnack();
  useNotices(
    useCallback(
      (n: Notice) => {
        const added = changesReport(n);
        if (n.keySettled === "adopted") snack(added === null ? KEY_ADOPTED : `${KEY_ADOPTED} ${added}`);
        else if (added !== null) snack(added);
      },
      [snack],
    ),
  );
}

function Shell({ sidebarOpen, onMenu }: { sidebarOpen: boolean; onMenu: () => void }) {
  const { data: lists, error } = useView(fetchLists);
  const engineError = useEngineError();
  const route = useRoute();
  const failure = engineError ?? error;
  const engine = useEngine();
  const snack = useSnack();
  const hideUndo = useHideUndo();
  useChangesAddedNotice();
  const updated = useUpdated();
  // The moment the create-task dialog was opened (its date and time defaults come from it); null when closed.
  const [createOpenedAt, setCreateOpenedAt] = useState<Date | null>(null);
  const [creatingList, setCreatingList] = useState(false);
  const [editingTags, setEditingTags] = useState(false);
  const [shortcuts, setShortcuts] = useState(false);
  const [settings, setSettings] = useState(false);
  const [importing, setImporting] = useState(false);
  const openImport = useCallback(() => {
    setSettings(false);
    setImporting(true);
  }, []);
  const settingsButton = useRef<HTMLButtonElement>(null);
  // The button that opened the import can be gone by now (Settings closed, or the list isn't empty any more).
  const importClosed = () => {
    if (document.activeElement === document.body) settingsButton.current?.focus();
  };
  const { mode } = useDeviceMode();
  const serverVersion = useServerVersion(mode === "synced", settings);

  const createList = async (name: string) => {
    if (!engine) throw new Error("Engine not ready");
    hideUndo();
    await engine.call({ op: "exec", command: { CreateList: { name } } });
    setCreatingList(false);
    snack("List created");
  };
  const openCreate = () => setCreateOpenedAt(new Date());
  // On a phone the sidebar lies over the page, closed until the menu button opens it; whether it is open isn't kept.
  const phone = useMediaQuery((t: Theme) => t.breakpoints.down("sm"));
  // Kept as the page it was opened on, so Back closes it too.
  const [menuOn, setMenuOn] = useState<Route | null>(null);
  if (!phone && menuOn) setMenuOn(null);
  const closeMenu = () => setMenuOn(null);
  const sidebar = (
    <Sidebar
      lists={lists}
      phone={phone}
      onLeave={closeMenu}
      onCreate={openCreate}
      onNewList={() => setCreatingList(true)}
      onEditTags={() => setEditingTags(true)}
    />
  );

  return (
    <Box sx={{ height: "100vh", "@supports (height: 100dvh)": { height: "100dvh" }, display: "flex", flexDirection: "column" }}>
      <GlobalShortcuts onCreate={openCreate} onNewList={() => setCreatingList(true)} onShortcuts={() => setShortcuts(true)} />
      <TopBar route={route} lists={lists ?? []} onMenu={phone ? () => setMenuOn(route) : onMenu} onShortcuts={() => setShortcuts(true)} onSettings={() => setSettings(true)} settingsButton={settingsButton} versionsDiffer={serverVersion !== null && serverVersion !== __VELVET_VERSION__} />
      {failure && <Alert severity="error">{failure.message}</Alert>}
      {updated && (
        <Alert
          severity="info"
          action={
            <Button color="inherit" size="small" onClick={() => location.reload()}>
              Reload
            </Button>
          }
        >
          Velvet was updated.
        </Alert>
      )}
      <Reminders />
      <Box sx={{ flex: 1, minHeight: 0, display: "flex" }}>
        {phone ? (
          <Drawer open={menuOn === route} onClose={closeMenu} slotProps={{ paper: { "aria-label": "Main menu" } }}>
            {sidebar}
          </Drawer>
        ) : (
          sidebarOpen && sidebar
        )}
        {/* With one list, an empty one means that there is nothing here yet. */}
        <OpenImportContext.Provider value={lists?.length === 1 ? openImport : null}>
          <Board route={route} lists={lists} />
        </OpenImportContext.Provider>
      </Box>
      <CreateDialog open={createOpenedAt !== null} lists={lists ?? []} now={createOpenedAt ?? new Date()} tz={localTz()} onClose={() => setCreateOpenedAt(null)} />
      <ListNameDialog open={creatingList} title="Create new list" onSubmit={createList} onClose={() => setCreatingList(false)} />
      <EditTagsDialog open={editingTags} onClose={() => setEditingTags(false)} />
      <ShortcutsDialog open={shortcuts} onClose={() => setShortcuts(false)} />
      <SettingsDialog open={settings} onClose={() => setSettings(false)} onImport={openImport} serverVersion={serverVersion} />
      <ImportDialog open={importing} onClose={() => setImporting(false)} onExited={importClosed} />
    </Box>
  );
}
