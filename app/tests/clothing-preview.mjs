// Opt-in Windows/WebView2 smoke test using a running development app and local GTA fixtures.
import assert from "node:assert/strict";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { chromium } from "playwright-core";

const source = process.env.STAR_PREVIEW_SAMPLES;
assert(source, "Set STAR_PREVIEW_SAMPLES to a small FiveM pack with at least one visibly different variant pair.");
const browser = await chromium.connectOverCDP(process.env.STAR_PREVIEW_CDP ?? "http://localhost:9331");
const context = browser.contexts()[0];
const page = context.pages().find((tab) => !tab.url().includes("#clothing-preview/"));
assert(page, "The main app WebView was not found.");
const invoke = (command, args = {}) => page.evaluate(([cmd, payload]) => window.__TAURI_INTERNALS__.invoke(cmd, payload), [command, args]);
const btn = (label) => page.getByRole("button", { name: label, exact: true });
const dir = await mkdtemp(join(tmpdir(), "star-preview-e2e-"));
const errors = [];
page.on("pageerror", (error) => errors.push(error.message));
let project;
try {
  await page.waitForFunction(() => !!document.querySelector(".shell"));
  if (await page.locator(".tour").isVisible()) await page.locator(".tour button").first().click();
  if (process.env.STAR_PREVIEW_SCREENSHOTS) await page.emulateMedia({ colorScheme: "dark" });
  assert.equal(await invoke("project_info"), null, "Run this test in a fresh app instance.");
  await page.evaluate(() => {
    window.previewContexts = [];
    const getContext = HTMLCanvasElement.prototype.getContext;
    HTMLCanvasElement.prototype.getContext = function (kind, ...args) {
      const context = getContext.call(this, kind, ...args);
      if (kind === "webgl2" && context) window.previewContexts.push(context);
      return context;
    };
  });
  project = await invoke("create_project", { parent: dir, name: "Preview Test" });
  const job = await invoke("start_import", { paths: [resolve(source)] });
  for (let attempt = 0; ; attempt++) {
    const status = (await invoke("list_jobs")).find((item) => item.id === job)?.status;
    if (status === "completed") break;
    assert(attempt < 150 && status !== "failed" && status !== "cancelled", "Sample pack import did not complete.");
    await delay(200);
  }
  await btn(/^(Textures|Texturen)$/).click();
  const sort = page.getByLabel(/^(Sort textures|Texturen sortieren)$/);
  await sort.selectOption("resolutionDesc");
  const largest = (await invoke("list_textures", { filter: { sort: "resolutionDesc" }, offset: 0, limit: 1 })).rows[0];
  await page.waitForFunction(({ width, height }) => document.querySelector(".texture-dimensions")?.textContent === width + "×" + height, largest);
  await sort.selectOption("memoryDesc");
  const heaviest = (await invoke("list_textures", { filter: { sort: "memoryDesc" }, offset: 0, limit: 1 })).rows[0];
  await page.waitForFunction((name) => document.querySelector(".list-row .mono")?.title === name, heaviest.fileName);
  if (process.env.STAR_PREVIEW_SCREENSHOTS) await page.screenshot({ path: join(process.env.STAR_PREVIEW_SCREENSHOTS, "texture-list.png") });
  await btn(/^(Clothing|Kleidung)$/).click();
  const tiles = page.locator(".gallery-open");
  await tiles.first().waitFor();
  await page.locator(".gallery-picture img").first().waitFor();
  // Select a real variant pair whose textures differ; file names alone don't
  // guarantee different pixels (some packs contain alias variants).
  const list = await invoke("list_items", { filter: {}, offset: 0, limit: 100 });
  let candidate;
  for (const row of list.rows) {
    const detail = await invoke("get_item", { id: row.id });
    if (!detail.drawables.length || detail.variations.length < 2) continue;
    const load = (variant) => invoke("clothing_model_textures", { fileId: detail.drawables[0].id, drawable: 0, variant: variant.file.id });
    const [a, b] = await Promise.all(detail.variations.slice(0, 2).map(load));
    if (a.materials.some((mat, i) => mat.diffuse && a.images[mat.diffuse] !== b.images[b.materials[i]?.diffuse])) {
      candidate = row;
      break;
    }
  }
  assert(candidate, "No two visibly different diffuse variants in the sample.");
  const search = page.getByRole("searchbox");
  await search.fill(candidate.slotCode + "_" + String(candidate.drawable).padStart(3, "0"));
  await page.waitForFunction(() => document.querySelectorAll(".gallery-open").length === 1);
  await tiles.first().dblclick();
  const canvas = page.locator(".model-canvas canvas");
  await canvas.waitFor();
  await page.locator(".preview-status").waitFor({ state: "hidden" });
  await page.locator(".preview-status-corner").waitFor({ state: "hidden" });
  await btn(/^(Front|Vorne)$/).click();
  const front = await canvas.screenshot({ animations: "disabled" });
  await btn(/^(Zoom in|Vergrößern)$/).click();
  assert.notDeepEqual(await canvas.screenshot({ animations: "disabled" }), front, "Zoom must redraw the model.");
  await btn(/^(Back|Hinten)$/).click();
  assert.notDeepEqual(await canvas.screenshot({ animations: "disabled" }), front, "Camera controls must redraw the model.");
  await btn(/^(Front|Vorne)$/).click();
  await page.locator(".preview-variant").nth(1).click();
  await page.locator(".preview-status-corner").waitFor({ state: "hidden" });
  assert.notDeepEqual(await canvas.screenshot({ animations: "disabled" }), front, "Variant switch must redraw the material.");
  if (process.env.STAR_PREVIEW_SCREENSHOTS) await page.screenshot({ path: join(process.env.STAR_PREVIEW_SCREENSHOTS, "model.png") });
  await page.setViewportSize({ width: 980, height: 680 });
  await page.locator(".clothing-back").waitFor();
  assert.equal(await tiles.first().isVisible(), false);
  assert.equal(await page.evaluate(() => !!document.fullscreenElement), false);
  if (process.env.STAR_PREVIEW_SCREENSHOTS) await page.screenshot({ path: join(process.env.STAR_PREVIEW_SCREENSHOTS, "model-narrow.png") });
  await page.setViewportSize({ width: 1280, height: 820 });
  // Switching away and back releases the retired canvas and creates one new context.
  for (let attempt = 0; attempt < 4; attempt++) {
    await page.getByRole("tab", { name: /^(Texture|Textur)$/ }).click();
    await page.locator(".texture-stage img").waitFor();
    assert.equal(await canvas.count(), 0);
    if (attempt < 3) {
      await page.getByRole("tab", { name: /^3D[ -][Mm]odell?$/ }).click();
      await canvas.waitFor();
      await page.locator(".preview-status").waitFor({ state: "hidden" });
      assert.equal(await canvas.count(), 1);
    }
  }
  await page.getByLabel(/^(Farbkanal|Color channel)$/).selectOption("alpha");
  await page.getByRole("checkbox", { name: /^(Vergleichen|Compare)$/ }).check();
  await page.locator(".texture-stage img").nth(1).waitFor();
  if (process.env.STAR_PREVIEW_SCREENSHOTS) await page.screenshot({ path: join(process.env.STAR_PREVIEW_SCREENSHOTS, "texture.png") });
  await page.getByLabel(/^(Mip-Stufe|Mip level)$/).selectOption("1");
  await page.locator(".texture-stage img").nth(1).waitFor();
  await page.waitForFunction(() => window.previewContexts.length >= 4 &&
    window.previewContexts.every((context) => context.isContextLost()));
  await btn(/^(Separates Fenster|Separate window)$/).click();
  let detached;
  for (let attempt = 0; attempt < 50 && !detached; attempt++) {
    detached = context.pages().find((tab) => tab.url().includes("#clothing-preview/" + project.id));
    if (!detached) await delay(200);
  }
  assert(detached, "The native preview window did not appear.");
  await detached.locator(".detached-preview .model-canvas canvas").waitFor();
  await detached.locator(".preview-status").waitFor({ state: "hidden" });
  assert.equal(await detached.locator(".model-canvas canvas").count(), 1);
  const second = list.rows.find((row) => row.id !== candidate.id && row.hasModel);
  assert(second, "Include a second model to test preview-window reuse.");
  await invoke("open_clothing_preview", { itemId: second.id });
  await detached.waitForURL((url) => url.hash === "#clothing-preview/" + project.id + "/" + second.id);
  await detached.locator(".detached-preview .model-canvas canvas").waitFor();
  assert.equal(context.pages().filter((tab) => tab.url().includes("#clothing-preview/")).length, 1);
  await page.locator(".preview-edit-actions").getByRole("button", { name: "Texture Studio", exact: true }).click();
  await btn(/^(View clothing item|Kleidungsstück ansehen)$/).click();
  await page.waitForFunction(() => document.querySelectorAll(".preview-variant")[1]?.getAttribute("aria-pressed") === "true");
  // Showroom: the same item twice shows two colours; turning one around redraws the room.
  await btn("Showroom").first().click();
  await page.locator(".showroom-stage canvas").waitFor();
  await page.getByRole("searchbox").fill(candidate.slotCode + "_" + String(candidate.drawable).padStart(3, "0"));
  await page.waitForFunction(() => document.querySelectorAll(".gallery-open").length === 1);
  const stage = page.locator(".showroom-stage");
  const emptyRoom = await stage.screenshot();
  await tiles.first().click();
  await tiles.first().click();
  const slots = page.locator(".showroom-slot");
  await slots.nth(1).waitFor();
  await page.waitForFunction(() => !document.querySelector(".showroom-slot [role=progressbar]"));
  assert.deepEqual(await slots.locator("select").evaluateAll((all) => all.map((s) => s.value)), ["0", "1"]);
  await delay(500);
  const filled = await stage.screenshot();
  assert.notDeepEqual(filled, emptyRoom, "Items must appear in the showroom.");
  if (process.env.STAR_PREVIEW_SCREENSHOTS) await page.screenshot({ path: join(process.env.STAR_PREVIEW_SCREENSHOTS, "showroom.png") });
  await slots.first().getByRole("button", { name: /^(Front|Vorne)$/ }).click();
  await delay(200);
  assert.notDeepEqual(await stage.screenshot(), filled, "Turning an item must redraw the showroom.");
  assert.deepEqual(errors, []);
  console.log("WebView2 gallery, YDD camera and variant switches, texture controls, viewer teardown, detached preview and showroom passed.");
} finally {
  if (project) {
    await invoke("close_project").catch(() => {});
    await invoke("forget_recent", { path: project.path }).catch(() => {});
  }
  await browser.close();
  await rm(dir, { recursive: true, force: true });
}
