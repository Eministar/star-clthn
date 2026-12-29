// Run against an isolated debug instance. STAR_PREVIEW_SAMPLES points to a clothing pack; only a temporary copy is changed.
import assert from "node:assert/strict";
import { cp, mkdtemp, readdir, readFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { chromium } from "playwright-core";

const browser = await chromium.connectOverCDP("http://127.0.0.1:9331");
const page = browser.contexts()[0].pages()[0];
page.setDefaultTimeout(10000);
const invoke = (cmd, args = {}) => page.evaluate(([c, a]) => window.__TAURI_INTERNALS__.invoke(c, a), [cmd, args]);
const shot = (name) => process.env.STAR_SHOTS && page.screenshot({ path: join(process.env.STAR_SHOTS, name + ".png") });
const settle = async () => {
  for (let i = 0; (await invoke("list_jobs")).some((j) => j.status === "running"); i++) {
    assert(i < 200, "job timeout");
    await delay(200);
  }
};
const dir = await mkdtemp(join(tmpdir(), "star-generate-"));
const pack = join(dir, "pack");
await cp(resolve(process.env.STAR_PREVIEW_SAMPLES), pack, { recursive: true });
const files = async () => (await readdir(pack, { recursive: true })).filter((f) => /\.(ytd|ymt)$/i.test(f)).sort();
const content = async () => Promise.all((await files()).map(async (f) => [f, (await readFile(join(pack, f))).toString("base64")]));
try {
  await page.waitForSelector(".shell");
  if (await page.locator(".tour").isVisible()) await page.locator(".tour button").first().click();
  await page.setViewportSize({ width: 1280, height: 900 });
  const before = await content();
  await invoke("create_project", { parent: dir, name: "Generator" });
  await invoke("start_import", { paths: [pack] });
  await settle();
  await page.reload();
  await page.locator(".nav").getByRole("button", { name: /^(Kleidung|Clothing)$/ }).click();
  await page.locator(".gallery-open").first().click();
  await page.getByRole("button", { name: /^(Farben bearbeiten|Edit colours)/ }).first().click();
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("option").first().click();
  await dialog.getByRole("button", { name: /^(Farben & Logo|Colours & logo)$/ }).click();
  await dialog.getByPlaceholder(/^Name, /).nth(0).fill("Blau");
  await dialog.getByRole("button", { name: /^(Farbe hinzufügen|Add colour)$/ }).click();
  await dialog.getByPlaceholder(/^Name, /).nth(1).fill("Rot");
  await page.waitForFunction(() => document.querySelectorAll("[data-result] img").length === 2);
  await delay(500);
  await shot("generator");
  assert.deepEqual(await content(), before, "Preview must not touch the pack");
  await dialog.getByRole("button", { name: /^(2 erzeugen|Create 2)$/ }).click();
  await page.waitForFunction(() => document.querySelectorAll('[role="option"]').length === 3, null, { timeout: 40000 }); // BC7 is slow in debug builds
  await dialog.getByRole("button", { name: /^(Änderungen anzeigen|Show changes)$/ }).click();
  await dialog.getByRole("button", { name: /^(Änderungen ausführen|Apply changes)$/ }).click();
  await delay(300);
  await settle();
  const after = await content();
  assert.equal(after.length, before.length + 2);
  // Every old texture keeps its name and bytes, only the YMT may change.
  for (const [f, data] of before.filter(([f]) => /\.ytd$/i.test(f)))
    assert.equal(after.find(([g]) => g === f)?.[1], data, f);
  await delay(1500);
  await shot("generated");
  const [change] = await invoke("change_history", { kind: "variants" });
  await invoke("start_undo_change", { backupDir: change.backupDir });
  await settle();
  assert.deepEqual(await content(), before, "Undo restores the pack");
  console.log("ok", after.map(([f]) => f).filter((f) => !before.some(([g]) => g === f)));
} finally {
  await browser.close();
}
