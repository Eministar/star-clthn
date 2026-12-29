// Logo and text directly on the model. Isolated debug instance, STAR_PREVIEW_SAMPLES points to a pack; only a copy is changed.
import assert from "node:assert/strict";
import { cp, mkdtemp, readdir, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { chromium } from "playwright-core";

const browser = await chromium.connectOverCDP("http://127.0.0.1:9331");
const page = browser.contexts()[0].pages()[0];
page.setDefaultTimeout(15000);
const errors = [];
page.on("pageerror", (e) => errors.push(e.message));
const invoke = (cmd, args = {}) => page.evaluate(([c, a]) => window.__TAURI_INTERNALS__.invoke(c, a), [cmd, args]);
const shot = (name) => process.env.STAR_SHOTS && page.screenshot({ path: join(process.env.STAR_SHOTS, `design-${name}.png`) });
const button = (name) => page.getByRole("button", { name });
const settle = async () => {
  for (let i = 0; (await invoke("list_jobs")).some((j) => j.status === "running"); i++) { assert(i < 200, "job timeout"); await delay(200); }
};
const dir = await mkdtemp(join(tmpdir(), "star-design-"));
const pack = join(dir, "pack");
await cp(resolve(process.env.STAR_PREVIEW_SAMPLES), pack, { recursive: true });
const textures = async () => (await readdir(pack, { recursive: true })).filter((f) => f.endsWith(".ytd")).length;
// Fingerprint and centre of everything that differs from the untouched texture.
const texture = () => page.evaluate(() => {
  const c = document.querySelector(".layer-texture canvas"), data = c.getContext("2d").getImageData(0, 0, c.width, c.height).data;
  window.untouched ??= data;
  let n = 0, x = 0, y = 0, sum = 0;
  for (let i = 0; i < data.length; i += 4) {
    if (data[i] === window.untouched[i] && data[i + 1] === window.untouched[i + 1] && data[i + 2] === window.untouched[i + 2]) continue;
    n++; x += (i / 4) % c.width; y += Math.floor(i / 4 / c.width); sum = (sum * 31 + data[i] + i) % 1e9;
  }
  return { n, x: n && x / n, y: n && y / n, sum };
});
const ready = async () => { await delay(150); await page.locator(".layer-editor[data-ready=true]").waitFor(); };
const at = async (selector) => { const b = await page.locator(selector).first().boundingBox(); return [b.x + b.width / 2, b.y + b.height / 2]; };
const drag = async ([x, y], [dx, dy], steps = 8) => {
  await page.mouse.move(x, y); await page.mouse.down();
  await page.mouse.move(x + dx, y + dy, { steps }); await page.mouse.up();
  await ready();
};
try {
  await page.waitForSelector(".shell");
  if (await page.locator(".tour").isVisible()) await page.locator(".tour button").first().click();
  await page.setViewportSize({ width: 1400, height: 950 });
  await invoke("create_project", { parent: dir, name: "Design" });
  await invoke("start_import", { paths: [pack] });
  await settle();
  await page.reload();
  await page.locator(".nav").getByRole("button", { name: /^(Kleidung|Clothing)$/ }).click();
  await page.locator(".gallery-open").nth(Number(process.env.STAR_ITEM ?? 0)).click();
  await button(/^(Logo oder Text|Logo or text)$/).click();
  await page.getByTestId("placement").waitFor();
  await page.locator(".model-toolbar").getByRole("button", { name: /^(Vorne|Front)$/ }).click();
  await delay(1000);
  assert.equal((await texture()).n, 0);

  // Drop a picture on the chest.
  const logo = join(dir, "logo.png");
  const png = await page.evaluate(() => {
    const c = Object.assign(document.createElement("canvas"), { width: 400, height: 240 }), x = c.getContext("2d");
    x.fillStyle = "#e6007a"; x.fillRect(0, 0, 400, 240); x.fillStyle = "#fff"; x.font = "bold 130px Arial"; x.textAlign = "center"; x.fillText("STAR", 200, 165);
    return c.toDataURL().split(",")[1];
  });
  await writeFile(logo, Buffer.from(png, "base64"));
  const middle = await at(".model-canvas");
  const ratio = await page.evaluate(() => devicePixelRatio);
  await invoke("plugin:event|emit", { event: "tauri://drag-drop", payload: { paths: [logo], position: { x: (middle[0] - 70) * ratio, y: (middle[1] - 60) * ratio } } });
  await page.locator(".model-frame polygon").waitFor();
  await ready();
  const dropped = await texture();
  assert(dropped.n > 500, "the logo is part of the texture");
  await shot("dropped");

  // Move, resize and turn it with the mouse. The rest of the model keeps its place.
  const points = () => page.locator(".model-frame polygon").getAttribute("points");
  const corner = async () => (await points()).split(" ").map((p) => p.split(",").map(Number));
  const centre = async () => at(".model-frame polygon");
  const width = async () => { const c = await corner(); return Math.hypot(c[1][0] - c[0][0], c[1][1] - c[0][1]); };
  const before = await centre();
  await drag(before, [10, 45]);
  const after = await centre();
  assert(Math.hypot(after[0] - before[0] - 10, after[1] - before[1] - 45) < 12, `follows the mouse: ${before} ${after}`);
  assert.notEqual((await texture()).sum, dropped.sum);
  const small = await width();
  const box = await page.locator(".model-frame").boundingBox();
  const [cx, cy] = (await corner())[2];
  await drag([box.x + cx, box.y + cy], [40, 24]);
  assert(await width() > small * 1.2, "grows");
  await drag(await at("[data-testid=turn]"), [70, 40]);
  const turned = await corner();
  assert(Math.abs(turned[1][1] - turned[0][1]) > 15, "turns");
  await shot("moved");
  const pixels = await texture();
  await page.keyboard.press("Control+z");
  await ready();
  assert.notEqual((await texture()).sum, pixels.sum);
  await page.keyboard.press("Control+y");
  await ready();
  assert.equal((await texture()).sum, pixels.sum, "undo and redo");

  // Beside the logo the mouse turns the view and leaves the texture alone.
  await drag([middle[0] - 100, box.y + box.height - 40], [120, 0]);
  assert.equal((await texture()).sum, pixels.sum);
  await page.locator(".model-toolbar").getByRole("button", { name: /^(Vorne|Front)$/ }).click();

  // Text appears on the clothing and can be typed at once.
  await page.evaluate(() => { delete window.untouched; });
  await texture(); // from here on only the text counts as a difference
  await button(/^Text$/).click();
  await page.waitForFunction(() => document.activeElement?.getAttribute("aria-label") === "Text");
  await page.keyboard.type("POLICE");
  await ready();
  await shot("text");
  await button(/^(Mehr|More)$/).click();
  await page.getByRole("menuitem", { name: /^(2D-Textur zeigen|Show 2D texture)$/ }).click();
  await delay(400);
  await shot("both");

  // Dragging in the 2D texture moves the same element on the model.
  const old = await points();
  const spot = await page.evaluate(() => { const c = document.querySelector(".layer-texture canvas").getBoundingClientRect(); return [c.x, c.y, c.width]; });
  const size = await page.evaluate(() => document.querySelector(".layer-texture canvas").width);
  const t = await texture();
  await drag([spot[0] + t.x * spot[2] / size, spot[1] + t.y * spot[2] / size], [12, 8]);
  assert.notEqual(await points(), old, "both views show the same document");

  // How fast the texture follows the mouse.
  await button(/^(Bild|Image) 1$/).click();
  await delay(200);
  const c = await centre();
  await page.evaluate(() => { window.frames = []; let last = performance.now(); const f = (t) => { window.frames.push(t - last); last = t; window.raf = requestAnimationFrame(f); }; window.raf = requestAnimationFrame(f); });
  await page.mouse.move(...c); await page.mouse.down();
  const path = new Set();
  for (let i = 0; i < 40; i++) { await page.mouse.move(c[0] + Math.sin(i / 5) * 30, c[1] + i / 2); path.add(await points()); }
  await page.mouse.up();
  const times = await page.evaluate(() => { cancelAnimationFrame(window.raf); return window.frames.slice(1).sort((a, b) => a - b); });
  assert(path.size > 25, `moves along with the mouse: ${path.size}`);
  console.log(`Texture ${size} px, frame while dragging: median ${Math.round(times[times.length >> 1])} ms, slowest ${Math.round(times.at(-1))} ms`);
  await ready();

  // Into the pack as a colour of its own.
  const count = await textures();
  const colours = page.locator(".preview-variant");
  await button(/^(Speichern|Save)$/).click();
  await shot("save");
  await page.getByRole("menuitem", { name: /^(Als neue Farbe|As a new colour)/ }).click();
  await page.waitForFunction(() => document.querySelector(".preview-variant[aria-pressed=true]")?.innerText.startsWith("B"), null, { timeout: 45000 });
  assert.equal(await textures(), count + 1);
  assert.equal(await colours.count(), 2);
  assert.equal(await page.getByRole("dialog").count(), 0, "saving takes no further steps");
  await delay(1200);
  await shot("added");

  // Replacing keeps the number of colours, and both changes can be undone.
  await button(/^(Logo oder Text|Logo or text)$/).click();
  await page.getByTestId("placement").waitFor();
  await button(/^Text$/).click();
  await ready();
  await button(/^(Speichern|Save)$/).click();
  await page.getByRole("menuitem", { name: /^(Diese Farbe ersetzen|Replace this colour)/ }).click();
  await page.waitForFunction(() => document.querySelector(".preview-variant[aria-pressed=true]")?.innerText.startsWith("B"), null, { timeout: 45000 });
  assert.equal(await textures(), count + 1);
  const history = await invoke("change_history", { kind: "variants" });
  assert.equal(history.length, 2);
  for (const h of history) { await invoke("start_undo_change", { backupDir: h.backupDir }); await delay(200); await settle(); }
  assert.equal(await textures(), count);
  await delay(1000);
  await button(/^(Farben bearbeiten|Edit colours)/).first().click();
  await delay(500);
  await shot("colours");
  assert.deepEqual(errors, []);
  console.log("Design on the model passed.");
} catch (e) {
  await shot("fail");
  console.log((await page.locator("body").innerText()).slice(0, 900), errors);
  throw e;
} finally {
  await invoke("close_project").catch(() => {});
  await browser.close();
  await rm(dir, { recursive: true, force: true }).catch(() => {});
}
