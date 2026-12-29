"use client";
import Image from "next/image";
import Link from "next/link";
import { AppBar, Box, Button, Container, IconButton, Toolbar, Tooltip, Typography } from "@mui/material";
import GitHub from "@mui/icons-material/GitHub";
import icon from "@/assets/icon.png";
import { links } from "@/links";
import { ThemeToggle } from "./ThemeToggle";

export function Nav() {
  return (
    <AppBar
      position="sticky"
      elevation={0}
      color="transparent"
      sx={(t) => ({
        backdropFilter: "blur(12px)",
        backgroundColor: "rgba(250,248,253,0.8)",
        borderBottom: "1px solid",
        borderColor: "divider",
        ...t.applyStyles("dark", { backgroundColor: "rgba(31,31,31,0.8)" }),
      })}
    >
      <Container maxWidth="lg">
        <Toolbar disableGutters sx={{ gap: { xs: 0.5, sm: 1 } }}>
          <Box component={Link} href="/" sx={{ display: "flex", alignItems: "center", gap: 1.25, color: "text.primary", textDecoration: "none", mr: "auto" }}>
            <Image src={icon} alt="" width={32} height={32} priority />
            <Typography component="span" sx={{ fontSize: 22, fontWeight: 500 }}>
              Velvet
            </Typography>
          </Box>
          <Button href={links.selfHost} color="inherit" sx={{ display: { xs: "none", sm: "inline-flex" } }}>
            Self-host
          </Button>
          <Button href={links.docs} color="inherit" sx={{ display: { xs: "none", sm: "inline-flex" } }}>
            Docs
          </Button>
          <Button href={links.app} color="inherit">
            Sign in
          </Button>
          <Tooltip title="GitHub">
            <IconButton href={links.github} aria-label="Velvet on GitHub" color="inherit">
              <GitHub />
            </IconButton>
          </Tooltip>
          <ThemeToggle />
        </Toolbar>
      </Container>
    </AppBar>
  );
}
