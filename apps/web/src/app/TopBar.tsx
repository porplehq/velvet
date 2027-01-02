import { useState, type Ref } from "react";
import { Badge, Box, IconButton, Menu, MenuItem, Typography, useTheme } from "@mui/material";
import type { ListSummary } from "../core/generated/ListSummary";
import { SearchBar } from "../search/SearchBar";
import { searchKeys } from "../keyboard/platform";
import { openSearch } from "../search/search";
import { Icon } from "./Icon";
import type { Route } from "./routes";
import { SyncStatus } from "./SyncStatus";

function Logo() {
  // The Velvet mark: accent row follows currentColor, the other two follow the theme's text colour.
  const theme = useTheme();
  return (
    <svg width="40" height="40" viewBox="0 0 36 36" fill="none" strokeWidth="3" strokeLinecap="round" aria-hidden="true">
      <circle cx="8" cy="9" r="3" fill="currentColor" />
      <path d="M15 9h16" stroke="currentColor" />
      <g opacity="0.4" fill={theme.palette.text.primary} stroke={theme.palette.text.primary}>
        <circle cx="8" cy="18" r="3" stroke="none" />
        <path d="M15 18h12" />
        <circle cx="8" cy="27" r="3" stroke="none" />
        <path d="M15 27h8" />
      </g>
    </svg>
  );
}

type Props = { route: Route; lists: ListSummary[]; onMenu: () => void; onShortcuts: () => void; onSettings: () => void; settingsButton: Ref<HTMLButtonElement>; /** The app and its server are on different versions: a dot on Settings, which says more. */ versionsDiffer: boolean };

export function TopBar({ route, lists, onMenu, onShortcuts, onSettings, settingsButton, versionsDiffer }: Props) {
  const [help, setHelp] = useState<HTMLElement | null>(null);
  return (
    <Box component="header" sx={{ minHeight: 64, display: "flex", flexWrap: route.page === "search" ? "wrap" : undefined, alignItems: "center", px: 1, gap: 0.5, flexShrink: 0 }}>
      <IconButton aria-label="Main menu" onClick={onMenu}>
        <Icon name="menu" />
      </IconButton>
      <Box sx={{ display: "flex", alignItems: "center", gap: 1, color: "primary.main", ml: 0.5 }}>
        <Logo />
        <Typography component="span" sx={{ fontSize: 22, color: "text.primary" }}>
          Velvet
        </Typography>
      </Box>
      {route.page === "search" ? (
        <SearchBar text={route.text} filters={route.filters} lists={lists} />
      ) : (
        <>
          <Box sx={{ flex: 1 }} />
          <IconButton aria-label="Search" title={`Search (${searchKeys()})`} onClick={openSearch}>
            <Icon name="search" />
          </IconButton>
        </>
      )}
      {/* It has only the keyboard shortcuts: not on a phone. */}
      <IconButton aria-label="Support" aria-haspopup="menu" onClick={(e) => setHelp(e.currentTarget)} sx={{ display: { xs: "none", sm: "inline-flex" } }}>
        <Icon name="help" />
      </IconButton>
      <Menu anchorEl={help} open={help !== null} onClose={() => setHelp(null)} slotProps={{ list: { dense: true } }}>
        <MenuItem
          onClick={() => {
            setHelp(null);
            onShortcuts();
          }}
        >
          Keyboard shortcuts
        </MenuItem>
      </Menu>
      <SyncStatus onSettings={onSettings} />
      <IconButton ref={settingsButton} aria-label={versionsDiffer ? "Settings (app and server versions differ)" : "Settings"} onClick={onSettings}>
        <Badge variant="dot" color="warning" overlap="circular" invisible={!versionsDiffer} data-testid="settings-dot">
          <Icon name="settings" />
        </Badge>
      </IconButton>
    </Box>
  );
}
