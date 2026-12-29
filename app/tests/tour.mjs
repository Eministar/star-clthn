// WebView2 smoke test: introduction and clothing type overview. Needs a fresh debug app and STAR_PREVIEW_SAMPLES.
import assert from "node:assert/strict";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { chromium } from "playwright-core";

const source = process.env.STAR_PREVIEW_SAMPLES;
assert(source, "Set STAR_PREVIEW_SAMPLES to a FiveM pack with several clothing types.");
const browser = await chromium.connectOverCDP(process.env.STAR_PREVIEW_CDP ?? "http://localhost:9331");
const page = browser.contexts()[0].pages().find((tab) => !tab.url().includes("#clothing-preview/"));
page.setDefaultTimeout(10000);
const invoke = (command, args = {}) => page.evaluate(([cmd, payload]) => window.__TAURI_INTERNALS__.invoke(cmd, payload), [command, args]);
const shot = async (name) => process.env.STAR_PREVIEW_SCREENSHOTS && page.screenshot({ path: join(process.env.STAR_PREVIEW_SCREENSHOTS, name + ".png") });
const dir = await mkdtemp(join(tmpdir(), "star-tour-"));
const errors = [];
page.on("pageerror", (error) => errors.push(error.message));
const tour = page.locator(".tour");
const next = tour.locator(".tour-actions button").last();
let project;

async function walk(name) {
  for (let step = 1; ; step++) {
    await delay(400);
    const text = await tour.locator("small").textContent();
    const total = Number(text.match(/\d+$/)[0]);
    assert.match(text, new RegExp(`\\b${step}\\b`));
    const box = await tour.locator(".tour-card").boundingBox();
    const size = await page.evaluate(() => [innerWidth, innerHeight]);
    assert(box.x >= 0 && box.y >= 0 && box.x + box.width <= size[0] && box.y + box.height <= size[1], `Step ${step} leaves the window.`);
    if (name === "project" && step > 1) assert.equal(await tour.locator(".tour-spot.none").count(), 0, `Step ${step} points at nothing.`);
    await shot(`tour-${name}-${step}`);
    await next.click();
    if (step === total) break;
  }
  await tour.waitFor({ state: "detached" });
}

try {
  await page.waitForSelector(".shell");
  assert.equal(await invoke("project_info"), null, "Run this test in a fresh app instance.");
  await page.evaluate(() => localStorage.removeItem("tour.done"));
  await page.reload();
  await tour.waitFor();
  await walk("empty");
  await page.reload();
  await page.waitForSelector(".shell");
  assert.equal(await tour.count(), 0, "The introduction starts only once by itself.");

  project = await invoke("create_project", { parent: dir, name: "Tour Test" });
  const job = await invoke("start_import", { paths: [resolve(source)] });
  for (let attempt = 0; ; attempt++) {
    const status = (await invoke("list_jobs")).find((item) => item.id === job)?.status;
    if (status === "completed") break;
    assert(attempt < 150 && status !== "failed" && status !== "cancelled", "Sample pack import did not complete.");
    await delay(200);
  }
  await page.reload();
  await page.locator(".nav-tour").click();
  await walk("project");

  await page.locator('.nav-item[data-page="clothing"]').click();
  const chips = page.locator(".category-bar button");
  await chips.nth(1).waitFor();
  const count = async (i) => Number((await chips.nth(i).locator(".category-count").textContent()).replace(/\D/g, ""));
  const items = async (filter) => (await invoke("list_items", { filter, offset: 0, limit: 1 })).total;
  assert.equal(await count(0), await items({}));
  let sum = 0;
  for (let i = 1; i < (await chips.count()); i++) {
    const slotCode = await chips.nth(i).getAttribute("title");
    assert.equal(await count(i), await items({ slotCode }), slotCode);
    sum += await count(i);
  }
  assert.equal(sum, await count(0));
  await chips.nth(1).click();
  assert.equal(await chips.nth(1).getAttribute("aria-pressed"), "true");
  await shot("categories");
  await chips.first().click();
  assert.equal(await chips.first().getAttribute("aria-pressed"), "true");
  assert.deepEqual(errors, []);
  console.log("Introduction and clothing type overview passed.");
} finally {
  if (project) {
    await invoke("close_project").catch(() => {});
    await invoke("forget_recent", { path: project.path }).catch(() => {});
  }
  await browser.close();
  await rm(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
}
