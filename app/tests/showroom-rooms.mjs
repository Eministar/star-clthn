// Room selection of the showroom in a browser with a simulated backend:
//   npx vite build && node tests/showroom-rooms.mjs
// STAR_DIST, STAR_CHROMIUM and STAR_SHOTS as in mac-ui.mjs; STAR_GARMENTS: folder with {geometry, maps} JSON files.
import { chromium } from "playwright-core";
import assert from "node:assert/strict";
import { createServer } from "node:http";
import { readdir, readFile } from "node:fs/promises";
import { extname, join } from "node:path";
import { fileURLToPath } from "node:url";

const dist = process.env.STAR_DIST ?? fileURLToPath(new URL("../dist", import.meta.url));
const types = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css" };
const server = createServer(async (req, res) => {
  try {
    const path = req.url === "/" ? "/index.html" : req.url.split("?")[0];
    const body = await readFile(join(dist, path));
    res.writeHead(200, { "Content-Type": types[extname(path)] ?? "application/octet-stream" }).end(body);
  } catch { res.writeHead(404).end(); }
}).listen(0, "127.0.0.1");
await new Promise((r) => server.once("listening", r));

/** Strip of quads through pairs of points, z is up. */
function strip(pairs) {
  const vertices = new Float32Array(pairs.flat().flatMap(([x, y, z]) => [x, y, z, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
  const indices = new Uint32Array(pairs.slice(1).flatMap((_, i) => [0, 1, 2, 1, 3, 2].map((n) => i * 2 + n)));
  const text = (a) => Buffer.from(a.buffer).toString("base64");
  return { geometry: { lod: "high", warnings: [], meshes: [{ vertices: text(vertices), indices: text(indices), shader: 0, hasUv: false }] },
    maps: { images: {}, warnings: [], materials: [{ name: "ped", diffuse: null, normal: null, specular: null, specularIntensity: null, specularFalloff: null, renderBucket: 0 }] } };
}
const circle = (n, point) => Array.from({ length: n + 1 }, (_, i) => point(i / n * Math.PI * 2));
const folder = process.env.STAR_GARMENTS;
const garments = folder
  ? await Promise.all((await readdir(folder)).filter((f) => f.endsWith(".json")).slice(0, 5).map(async (f) => JSON.parse(await readFile(join(folder, f), "utf8"))))
  : [
    strip(circle(40, (a) => [[Math.sin(a) * .25, Math.cos(a) * .15, 0], [Math.sin(a) * .2, Math.cos(a) * .12, .6]])), // shirt
    strip(circle(40, (a) => [0, .004].map((d) => [Math.sin(a) * .1, Math.cos(a) * .08, Math.cos(a) * .13 + d]))), // necklace
  ];

function backend(garments) {
  const items = garments.map((_, i) => ({
    id: i + 1, ped: "mp_m_freemode_01", gender: "male", kind: "component", slotCode: "jbib", slotIndex: 11, drawable: i, collection: "test",
    label: "Item " + i, suffix: "u", textureCount: 1, modelCount: 1, hasModel: true, sourceId: 1, resourceName: "test", totalBytes: 1, tags: [], favorite: false, issues: 0, maxSeverity: null,
  }));
  const replies = {
    app_info: () => ({ version: "0.0.0", dataDir: "", logsDir: "", defaultProjectsDir: "", accentColor: null, saveFilters: true }),
    get_settings: () => ({ language: "en", theme: "dark", workerThreads: 0, maxTextureSize: 2048, autoBackupHours: 24, backupsToKeep: 20, projectsDir: null, watchSources: true,
      thumbnailCacheMib: 128, mcp: { httpEnabled: false, port: 47821, allowNetwork: false, requireToken: false, token: "", permission: "read", allowedFolders: [] } }),
    project_info: () => ({ id: "p1", name: "Test", path: "/test", items: items.length, files: 2, drawableFiles: 2, textureFiles: 0, indexedBytes: 1, databaseBytes: 1,
      createdAt: "2026-12-01T10:00:00Z", lastImport: null, lastValidation: null, issues: [0, 0, 0, 0, 0] }),
    list_items: (a) => ({ rows: items.slice(a.offset, a.offset + a.limit), total: items.length, offset: a.offset }),
    get_item: (a) => ({ item: items[a.id - 1], drawables: [{ id: a.id }], variations: [], tags: [] }),
    clothing_model_info: () => [{ name: "", hash: 0, lods: ["high"], hasSkinWeights: false }],
    clothing_model_geometry: (a) => garments[a.fileId - 1].geometry,
    clothing_model_textures: (a) => garments[a.fileId - 1].maps,
    update_status: () => ({ currentVersion: "0.0.0", configured: false, catalog: false, packageSuffix: "", endpoint: "",
      prefs: { autoCheck: false, candidates: false, autoInstall: false, lastCheck: null }, available: null, busy: false }),
  };
  let id = 0;
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
  window.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main", windowLabel: "main" } },
    transformCallback: () => ++id, unregisterCallback() {}, convertFileSrc: (p) => p,
    async invoke(cmd, args) {
      if (cmd.startsWith("plugin:")) return ++id;
      if (replies[cmd]) return replies[cmd](args ?? {});
      return /^(list|recent|server_interrupted|issue_groups|.*history)/.test(cmd) ? [] : null;
    },
  };
}

const browser = await chromium.launch(process.env.STAR_CHROMIUM ? { executablePath: process.env.STAR_CHROMIUM } : { channel: "chrome" });
try {
  const page = await browser.newPage({ viewport: { width: 1500, height: 900 } });
  page.setDefaultTimeout(15000);
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.stack));
  await page.addInitScript(backend, garments);
  const open = async () => {
    await page.goto(`http://127.0.0.1:${server.address().port}/`);
    const tour = page.locator(".tour button").first();
    if (await tour.waitFor({ timeout: 3000 }).then(() => true, () => false)) await tour.click();
    await page.getByRole("button", { name: "Showroom", exact: true }).first().click();
    await ready();
  };
  const ready = async () => {
    await page.waitForFunction(() => document.querySelector(".showroom-stage canvas") && !document.querySelector(".showroom .preview-status, .showroom-slot [role=progressbar]"));
    await page.waitForTimeout(400);
  };
  const select = page.getByRole("combobox", { name: "Room", exact: true });
  await open();
  assert.equal(await select.inputValue(), "store");
  for (let i = 0; i < garments.length; i++) await page.locator(".gallery-open").nth(i).click();
  await page.locator(".showroom-slot").nth(garments.length - 1).waitFor();
  await ready();

  const rooms = await select.locator("option").evaluateAll((all) => all.map((o) => o.value));
  assert.deepEqual(rooms, ["store", "agency", "locker", "boutique", "street"]);
  const seen = new Set();
  for (const room of rooms) {
    await select.selectOption(room);
    await ready();
    assert.equal(await page.locator(".showroom-stage canvas").count(), 1);
    const image = await page.locator(".showroom-stage").screenshot();
    seen.add(image.toString("base64"));
    if (process.env.STAR_SHOTS) await page.screenshot({ path: join(process.env.STAR_SHOTS, `room-${room}.png`) });
  }
  assert.equal(seen.size, rooms.length, "every room looks different");
  assert.equal(await page.locator(".showroom-slot").count(), garments.length, "clothing stays on stage");

  // Switching faster than the rooms load keeps only the last one.
  for (const room of ["agency", "street", "boutique"]) await select.selectOption(room);
  await ready();
  assert.equal(await page.locator(".showroom-stage canvas").count(), 1);
  await open();
  assert.equal(await select.inputValue(), "boutique", "the room is remembered");
  assert.deepEqual(errors, []);
  console.log("ok: rooms");
} finally {
  await browser.close();
  server.close();
}
