// WebView2 smoke test: drop unsorted clothing on the builder, see new numbers, merge, undo.
// STAR_PREVIEW_SAMPLES: a pack with male or female jbib items. Needs a fresh debug app.
import assert from "node:assert/strict";
import { copyFile, mkdir, mkdtemp, readdir, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { chromium } from "playwright-core";

const samples = resolve(process.env.STAR_PREVIEW_SAMPLES);
const browser = await chromium.connectOverCDP("http://127.0.0.1:9331");
const page = browser.contexts()[0].pages()[0];
page.setDefaultTimeout(10000);
const invoke = (command, args = {}) => page.evaluate(([cmd, payload]) => window.__TAURI_INTERNALS__.invoke(cmd, payload), [command, args]);
const job = async (id) => {
  for (let i = 0; i < 150; i++) {
    const status = (await invoke("list_jobs")).find((x) => x.id === id)?.status;
    if (status === "completed") return;
    assert(status !== "failed" && status !== "cancelled", "Job " + status);
    await delay(100);
  }
  assert.fail("Job timeout");
};
const drop = (...paths) => invoke("plugin:event|emit", { event: "tauri://drag-drop", payload: { paths, position: { x: 400, y: 300 } } });
const root = await mkdtemp(join(tmpdir(), "star-smart-"));
const errors = [];
page.on("pageerror", (e) => errors.push(e.message));
let project;
try {
  await page.waitForSelector(".shell");
  if (await page.locator(".tour").isVisible()) await page.locator(".tour button").first().click();
  assert.equal(await invoke("project_info"), null, "Run this test in a fresh app instance.");
  const all = (await readdir(samples, { recursive: true })).filter((f) => /\.y[td]d$/i.test(f));
  const models = all.filter((f) => /jbib_\d+_u\.ydd$/i.test(f)).slice(0, 2);
  assert.equal(models.length, 2, "Two jbib models are needed.");
  const textures = models.map((m) => all.find((f) => f.includes("jbib_diff_" + m.match(/_(\d+)_u/)[1] + "_a")));

  // target: a new pack made from the first model; source: the second one with names as Discord gives them
  await mkdir(join(root, "one"));
  for (const f of [models[0], textures[0]]) await copyFile(join(samples, f), join(root, "one", f.split(/[\\/]/).pop()));
  const target = join(root, "server_pack");
  const pack = (sources, newResource) => ({ type: "pack", sources, selection: null, newResource, genders: {},
    options: { maxPerCollection: 255, shopMeta: true, skipDuplicates: true } });
  await job(await invoke("start_merge", { plan: await invoke("plan_request", { request: pack([join(root, "one")], true), target }) }));
  await mkdir(join(root, "Neuer Ordner"));
  await copyFile(join(samples, models[1]), join(root, "Neuer Ordner", "br7xrwr.ydd"));
  await copyFile(join(samples, textures[1]), join(root, "Neuer Ordner", "r2qhh15.ytd"));

  project = await invoke("create_project", { parent: root, name: "Smart" });
  await job(await invoke("start_import", { paths: [target] }));
  await page.reload();
  await page.locator('.nav-item[data-page="builder"]').click();
  await page.getByText("server_pack").first().waitFor(); // the project's only pack is preselected
  await drop(join(root, "Neuer Ordner"));
  await page.getByRole("button", { name: /^(Alle: Mann|All: male)$/ }).waitFor(); // nothing tells the gender: ask
  await page.getByRole("button", { name: /^(Alle: Frau|All: female)$/ }).click();
  const number = page.locator(".new-number b");
  await number.waitFor();
  assert.equal(await number.textContent(), "001");
  assert.match(await page.locator(".number-range").textContent(), /001/);
  await page.getByRole("button", { name: /^(Ins Pack übernehmen|Add to the pack) \(1\)$/ }).waitFor();
  if (process.env.STAR_SHOTS) await page.screenshot({ path: join(process.env.STAR_SHOTS, "smart-import.png") });

  const model = join(root, "Neuer Ordner", "br7xrwr.ydd");
  const plan = await invoke("plan_request", { request: { ...pack([join(root, "Neuer Ordner")], false), genders: { [model]: "female" } }, target });
  assert.deepEqual(plan.errors, []);
  await job(await invoke("start_merge", { plan }));
  const files = await readdir(target, { recursive: true });
  assert(files.some((f) => f.endsWith("^jbib_001_u.ydd")) && files.some((f) => f.endsWith("^jbib_diff_001_a_uni.ytd")));
  // clean up the history the test made
  for (const h of await invoke("merge_history")) if (h.target.startsWith(root)) await invoke("undo_merge", { backupDir: h.backupDir });
  assert.deepEqual(errors, []);
  console.log("Dropped, renamed files: question, new number and merge passed.");
} finally {
  if (project) {
    await invoke("close_project").catch(() => {});
    await invoke("forget_recent", { path: project.path }).catch(() => {});
  }
  await browser.close();
  await rm(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
}
