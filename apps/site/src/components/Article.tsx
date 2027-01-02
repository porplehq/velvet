import type { ReactNode } from "react";
import { Box, Container, Typography } from "@mui/material";
import { Footer } from "./Sections";
import { Nav } from "./Nav";
import { onSale, policy } from "@/policy";

const UPDATED = "January 1, 2027";

const text = {
  fontSize: 17,
  lineHeight: 1.65,
  "& h2": { mt: 5, mb: 1.5, fontSize: 24, fontWeight: 500, lineHeight: 1.3 },
  "& h3": { mt: 3.5, mb: 1, fontSize: 18, fontWeight: 500, lineHeight: 1.4 },
  "& p": { my: 1.5 },
  "& ul": { my: 1.5, pl: 3 },
  "& li": { my: 1 },
  "& strong": { fontWeight: 500 },
  "& a": { color: "primary.main" },
} as const;

/** A page of text: the policies and Support. `live`: what it describes works already, before the service is on sale. */
export function Article({ title, dated, live, children }: { title: string; dated?: boolean; live?: boolean; children: ReactNode }) {
  return (
    <>
      <Nav />
      <Container component="main" maxWidth="md" sx={{ py: { xs: 5, md: 8 } }}>
        <Typography component="h1" sx={{ fontSize: { xs: 32, md: 42 }, fontWeight: 500, letterSpacing: "-0.01em", lineHeight: 1.15 }}>
          {title}
        </Typography>
        {dated && <Typography sx={{ mt: 1.5, color: "text.secondary" }}>Last updated: {UPDATED}</Typography>}
        {!onSale && !live && (
          <Box role="note" sx={{ mt: 3, p: 2.5, borderRadius: 2, bgcolor: "custom.navSelected", color: "custom.navSelectedText", lineHeight: 1.6 }}>
            Velvet Tasks Sync isn&apos;t on sale yet. This page describes how it will work when it opens, and may change before then.
          </Box>
        )}
        <Box sx={{ mt: 4, ...text }}>{children}</Box>
      </Container>
      <Footer />
    </>
  );
}

export function Email() {
  return <a href={`mailto:${policy.contactEmail}`}>{policy.contactEmail}</a>;
}

/** Who we are and how to reach us, at the end of each policy and on Support. */
export function Contact() {
  return (
    <p>
      Porple LLC
      <br />
      522 West Riverside Avenue, Suite 11144, Spokane, WA 99201, USA
      <br />
      <Email />
      <br />
      <a href="tel:+12062011750">+1 206 201 1750</a>
    </p>
  );
}
