// A small web server for the tests that need a deploy: it serves dist/ as one of several builds, and `/sync` from the
// sync server. Build "a" is dist/ as it is. In any other the app's scripts have other names (and the pages and scripts
// that name them follow), as after a change to the app; a name of another build than the one served is a 404.
import { readFileSync, readdirSync } from "node:fs";
import http from "node:http";
import type { AddressInfo } from "node:net";
import path from "node:path";
import { syncTarget } from "./fixtures";

const dist = path.resolve(import.meta.dirname, "../dist");
const TYPES: Record<string, string> = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".wasm": "application/wasm", ".svg": "image/svg+xml", ".png": "image/png", ".ico": "image/x-icon", ".woff2": "font/woff2", ".woff": "font/woff", ".txt": "text/plain" };

export type Deploys = {
  url: string;
  /** The build served from now on. */
  build: string;
  stop(): Promise<void>;
};

export async function serveDeploys(): Promise<Deploys> {
  const names = readdirSync(path.join(dist, "assets"));
  const scripts = names.filter((n) => /^(index|worker|dedicated-worker)-.*\.js$/.test(n));
  const renamed = (name: string, build: string) => (build === "a" ? name : name.replace(/\.js$/, `-${build}.js`));

  /** The file at `pathname` in `build`; null when there is none. */
  const read = (pathname: string, build: string): Buffer | null => {
    const asset = names.find((n) => `/assets/${scripts.includes(n) ? renamed(n, build) : n}` === pathname);
    const file = asset === undefined ? pathname.slice(1) : `assets/${asset}`;
    if (asset === undefined && !readdirSync(dist).includes(file)) return null;
    if (file === "assets") return null;
    const body = readFileSync(path.join(dist, file));
    if (![".html", ".js"].includes(path.extname(file))) return body;
    return Buffer.from(scripts.reduce((text, n) => text.replaceAll(n, renamed(n, build)), body.toString()));
  };

  const self: Deploys = {
    url: "",
    build: "a",
    stop: () =>
      new Promise((resolve) => {
        server.close(() => resolve());
        server.closeAllConnections();
      }),
  };

  const server = http.createServer((req, res) => {
    const { pathname, search } = new URL(req.url!, "http://x");
    if (pathname.startsWith("/sync")) {
      const to = http.request(`${syncTarget}${pathname.slice("/sync".length) || "/"}${search}`, { method: req.method, headers: { ...req.headers, host: new URL(syncTarget).host } }, (r) => {
        res.writeHead(r.statusCode!, r.headers);
        r.pipe(res);
      });
      to.on("error", () => res.destroy());
      res.on("close", () => to.destroy());
      req.pipe(to);
      return;
    }
    const asset = pathname.startsWith("/assets/");
    let body = read(pathname, self.build);
    const type = body === null ? ".html" : path.extname(pathname) || ".html";
    if (body === null && !asset) body = read("/index.html", self.build);
    // Nothing is left to the browser's own cache.
    res.writeHead(body === null ? 404 : 200, { "Content-Type": TYPES[type]!, "Cache-Control": "no-store" });
    res.end(body);
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  self.url = `http://127.0.0.1:${(server.address() as AddressInfo).port}`;
  return self;
}
