// macOS user interface in a browser with a simulated backend:
//   TAURI_ENV_PLATFORM=darwin npx vite build && node tests/mac-ui.mjs
// STAR_CHROMIUM   browser executable (default: installed Chrome)
// STAR_SHOTS      folder for screenshots
// The second pass removes browser features that the WebKit of old macOS
// versions lacks, to prove that the polyfills of the macOS build carry the UI.
import { chromium } from "playwright-core";
import assert from "node:assert/strict";
import { createServer } from "node:http";
import { readFile } from "node:fs/promises";
import { extname, join } from "node:path";

const dist = process.env.STAR_DIST ?? new URL("../dist", import.meta.url).pathname;
const shots = process.env.STAR_SHOTS;
const types = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css" };
const server = createServer(async (req, res) => {
  try {
    const path = req.url === "/" ? "/index.html" : req.url.split("?")[0];
    const body = await readFile(join(dist, path));
    res.writeHead(200, { "Content-Type": types[extname(path)] ?? "application/octet-stream" }).end(body);
  } catch { res.writeHead(404).end(); }
}).listen(0, "127.0.0.1");
await new Promise((r) => server.once("listening", r));

function backend() {
  const project = {
    id: "p1", name: "Winterkollektion", path: "/Users/demo/Documents/Clothing Projects/Winterkollektion", items: 412, files: 2380,
    drawableFiles: 412, textureFiles: 1968, indexedBytes: 1.9e9, databaseBytes: 4.2e6, createdAt: "2026-12-01T10:00:00Z",
    lastImport: "2026-12-20T10:00:00Z", lastValidation: "2026-12-20T10:01:00Z", issues: [1, 4, 12, 30, 0],
  };
  const items = Array.from({ length: 412 }, (_, i) => ({
    id: i + 1, ped: "mp_m_freemode_01", gender: "male", kind: "component", slotCode: "jbib", slotIndex: 11, drawable: i,
    collection: "winter", label: i % 5 ? null : "Winterjacke " + i, suffix: "u", textureCount: 1 + (i % 6), modelCount: 1,
    sourceId: 1, resourceName: "winter_pack", totalBytes: 2e6 + i * 1000, tags: [], favorite: false, issues: i % 9 ? 0 : 2, maxSeverity: i % 9 ? null : 2,
  }));
  const settings = {
    language: "de", theme: "system", workerThreads: 0, maxTextureSize: 2048, autoBackupHours: 24, backupsToKeep: 20, projectsDir: null,
    watchSources: true, thumbnailCacheMib: 128,
    mcp: { httpEnabled: false, port: 47821, allowNetwork: false, requireToken: false, token: "", permission: "read", allowedFolders: [] },
  };
  const page = (rows, a) => ({ rows: rows.slice(a.offset, a.offset + a.limit), total: rows.length, offset: a.offset });
  const replies = {
    app_info: () => ({ version: "0.0.0", dataDir: "~/Library/Application Support/StarClothingManager", logsDir: "/logs",
      defaultProjectsDir: "/Users/demo/Documents/Clothing Projects", accentColor: null, saveFilters: true }),
    get_settings: () => settings, save_settings: (a) => Object.assign(settings, a.settings), project_info: () => project,
    recent_projects: () => ["Sommerkollektion", "Uniformen"].map((name) => ({ name, path: "/Users/demo/Documents/" + name, exists: true, lastOpened: "2026-12-18T09:00:00Z" })),
    list_items: (a) => page(items, a),
    server_interrupted: () => [], list_sources: () => [], list_jobs: () => [], list_backups: () => [], merge_history: () => [],
    update_status: () => ({ currentVersion: "0.0.0", configured: true, catalog: true, packageSuffix: "_universal.app.tar.gz", endpoint: "",
      prefs: { autoCheck: true, candidates: false, autoInstall: false, lastCheck: "2026-12-24T09:00:00Z" }, available: null, busy: false }),
  };
  const calls = (window.calls = []);
  let id = 0;
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
  window.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main", windowLabel: "main" } },
    transformCallback: () => ++id, unregisterCallback() {}, convertFileSrc: (p) => p,
    async invoke(cmd, args) {
      calls.push([cmd, args]);
      if (cmd.startsWith("plugin:menu|new")) return [++id, String(id)];
      if (cmd.startsWith("plugin:")) return ++id;
      if (replies[cmd]) return replies[cmd](args ?? {});
      if (/^(list|recent|mcp_(tools|audit|client)|issue_groups|.*history|sync_links|texture_formats)/.test(cmd)) return /^list_(items|textures|issues)/.test(cmd) ? { rows: [], total: 0, offset: 0 } : [];
      return null;
    },
  };
}

/** Roughly Safari 11 (macOS 10.13), as far as it can be simulated. */
function oldWebKit() {
  delete window.ResizeObserver;
  Object.setPrototypeOf(MediaQueryList.prototype, Object.prototype); // no EventTarget before Safari 14
  delete Blob.prototype.arrayBuffer;
  delete Element.prototype.replaceChildren;
  for (const k of ["structuredClone", "queueMicrotask"]) delete window[k];
  for (const k of ["fromEntries", "hasOwn", "groupBy"]) delete Object[k];
  for (const k of ["at", "flat", "flatMap", "findLast", "findLastIndex", "toSorted", "toReversed", "toSpliced", "with"]) delete Array.prototype[k];
  for (const k of ["at", "replaceAll", "matchAll", "trimEnd", "trimStart"]) delete String.prototype[k];
  for (const k of ["allSettled", "any", "withResolvers"]) delete Promise[k];
}

const browser = await chromium.launch(process.env.STAR_CHROMIUM ? { executablePath: process.env.STAR_CHROMIUM } : { channel: "chrome" });
const luminance = (rgb) => rgb.match(/\d+/g).slice(0, 3).reduce((a, b) => a + Number(b), 0) / 3;
try {
  for (const old of [false, true]) for (const colorScheme of old ? ["light"] : ["light", "dark"]) {
    const context = await browser.newContext({
      userAgent: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko)",
      viewport: { width: 1280, height: 820 }, deviceScaleFactor: shots ? 2 : 1, colorScheme,
    });
    const page = await context.newPage();
    page.setDefaultTimeout(10000);
    const errors = [];
    page.on("pageerror", (e) => errors.push(e.stack));
    if (old) await page.addInitScript(oldWebKit);
    await page.addInitScript(backend);
    await page.goto(`http://127.0.0.1:${server.address().port}/`);
    // stands in for the vibrant sidebar of the real window
    await page.addStyleTag({ content: `body{background:${colorScheme === "dark" ? "#323234" : "#e4e4e8"}!important}` });
    const nav = (name) => page.locator("nav").getByRole("button", { name, exact: true }).click();
    const shot = async (name) => {
      await page.waitForTimeout(250);
      if (shots) await page.screenshot({ path: join(shots, `${name}-${old ? "old" : colorScheme}.png`) });
    };

    await page.locator(".tour button").first().click();
    await page.locator(".mac-toolbar h1").getByText("Winterkollektion").waitFor();
    assert(await page.locator("html.mac").count());
    assert(await page.locator(".mac-toolbar[data-tauri-drag-region]").count(), "window can be dragged");
    const bg = await page.locator(".content").evaluate((e) => getComputedStyle(e).backgroundColor);
    assert(colorScheme === "dark" ? luminance(bg) < 60 : luminance(bg) > 230, bg);
    await page.waitForFunction(() => window.calls.some(([c]) => c === "plugin:menu|set_as_app_menu"));
    await shot("home");
    for (const [name, file] of [[/^Projekt verwalten/, "projects"], ["Kleidung", "clothing"], ["Packs bauen", "builder"], ["KI-Assistenten", "integrations"], ["Einstellungen", "settings"]]) {
      await nav(name);
      await shot(file);
    }
    const sw = page.getByRole("switch", { name: /automatisch erkennen/ }).first();
    assert(await sw.isChecked());
    await nav("Startseite");
    await page.getByRole("button", { name: "Leeres Projekt anlegen" }).click();
    const [primary, cancel] = await Promise.all(["Erstellen", "Abbrechen"].map((name) => page.getByRole("dialog").getByRole("button", { name }).boundingBox()));
    assert(primary.x > cancel.x, "confirm button is on the right");
    await shot("dialog");
    await page.getByRole("dialog").getByRole("button", { name: "Abbrechen" }).click();
    await page.locator(".mac-sidebar-toggle").click();
    assert.equal(await page.locator("nav").count(), 0);
    assert((await page.locator(".mac-sidebar-toggle").boundingBox()).x >= 80, "toggle clears the window buttons");
    await shot("sidebar-hidden");
    assert.deepEqual(errors, []);
    await context.close();
    console.log(`ok: ${old ? "old WebKit features" : colorScheme}`);
  }
} finally {
  await browser.close();
  server.close();
}
