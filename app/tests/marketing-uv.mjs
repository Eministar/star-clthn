// Run against an isolated debug instance. STAR_PREVIEW_SAMPLES points to a complete clothing pack; only a temporary copy is used.
import assert from "node:assert/strict";
import { cp, mkdir, mkdtemp, readdir, readFile, stat, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { chromium } from "playwright-core";

const browser = await chromium.connectOverCDP("http://127.0.0.1:9331");
const page = browser.contexts()[0].pages()[0];
page.setDefaultTimeout(12000);
const invoke = (cmd, args = {}) => page.evaluate(([c, a]) => window.__TAURI_INTERNALS__.invoke(c, a), [cmd, args]);
const nav = (name) => page.locator(".nav").getByRole("button", { name }).click();
const shot = (name) => process.env.STAR_SHOTS && page.screenshot({ path: join(process.env.STAR_SHOTS, name + ".png") });
const dir = await mkdtemp(join(tmpdir(), "star-marketing-")), out = join(dir, "out"), pack = join(dir, "pack");
await mkdir(out);
await cp(resolve(process.env.STAR_PREVIEW_SAMPLES), pack, { recursive: true });
const settled = async () => {
  await delay(400);
  await page.waitForFunction(() => document.querySelector(".marketing-preview img")?.dataset.request, null, { timeout: 20000 });
  assert.equal(await page.locator(".marketing-stage [role=alert]").count(), 0);
};
try {
  await page.waitForSelector(".shell");
  if (await page.locator(".tour").isVisible()) await page.locator(".tour button").first().click();
  await page.setViewportSize({ width: 1400, height: 900 });
  await invoke("create_project", { parent: dir, name: "Marketing" });
  await invoke("start_import", { paths: [pack] });
  for (let i = 0; (await invoke("list_jobs")).some((j) => j.status === "running"); i++) { assert(i < 100); await delay(200); }
  await page.reload();
  // Only the native file dialogs are replaced; they answer with the export folder.
  await page.exposeFunction("dialogAnswer", () => out);
  await page.evaluate(() => {
    const send = window.fetch;
    window.fetch = async (url, init) => /ipc\.localhost\/plugin.*dialog.*(open|save)/.test(String(url))
      ? new Response(JSON.stringify(await window.dialogAnswer()), { headers: { "Content-Type": "application/json", "Tauri-Response": "ok" } })
      : send(url, init);
  });

  await nav("Showroom");
  await page.getByRole("tab", { name: /^(Produktbilder|Product pictures)$/ }).click();
  await page.getByRole("button", { name: /^(Alle Treffer|All results)$/ }).click();
  await settled();
  await shot("marketing-dark");
  await page.getByRole("button", { name: /^(Neu|New)$/ }).click();
  await page.getByLabel(/^(Markenname|Brand name)$/).fill("Musterstoff");
  await page.getByLabel(/^Website, Discord/).fill("example.com");
  const logo = join(dir, "logo.svg");
  await writeFile(logo, '<svg xmlns="http://www.w3.org/2000/svg" width="200" height="80"><rect width="200" height="80" rx="16" fill="#e33"/><circle cx="40" cy="40" r="24" fill="#fff"/></svg>');
  await page.locator('input[aria-label="Logo"]').setInputFiles(logo);
  await page.getByRole("button", { name: /^(Helles Studio|Bright studio)$/ }).click();
  await settled();
  await shot("marketing-brand");
  await page.getByRole("button", { name: /^(Exportieren|Export) \(2\)$/ }).click();
  await page.getByText(/2 (Bilder gespeichert|images saved)/).first().waitFor({ timeout: 15000 });
  const files = await readdir(out);
  assert.equal(files.length, 2, files.join());
  for (const f of files) {
    const png = await readFile(join(out, f));
    assert.deepEqual([png.readUInt32BE(16), png.readUInt32BE(20)], [1920, 1080], f);
  }
  if (process.env.STAR_SHOTS) await cp(join(out, files[0]), join(process.env.STAR_SHOTS, "marketing-export.png"));
  await delay(800);
  assert.equal((await invoke("marketing_read")).brands.at(-1).name, "Musterstoff");

  // Three more colours of the top, then variants, an outfit, a cut-out and cancelling.
  const rows = (await invoke("list_items", { filter: {}, offset: 0, limit: 9 })).rows;
  const top = rows.find((r) => r.slotCode === "jbib");
  const target = await invoke("variant_target_for_item", { itemId: top.id });
  const info = await invoke("variant_info", { target });
  const made = await invoke("stage_generated", { files: [info.variants[0].file], recipe: { colors: [["Blau", "#1f3a6e"], ["Rot", "#7a1f1f"], ["Sand", "#b69c74"]].map(([name, hex]) => ({ name, hex })) } });
  const plan = await invoke("plan_variants", { request: { target, items: [{ type: "existing", letter: "a" }, ...made.map((g) => ({ type: "file", path: g.path }))] } });
  await invoke("start_variants", { plan, labels: [null, ...made.map((g) => g.label)] });
  for (let i = 0; (await invoke("list_jobs")).some((j) => j.status === "running"); i++) { assert(i < 100); await delay(200); }
  const picks = [];
  for (const r of (await invoke("list_items", { filter: {}, offset: 0, limit: 9 })).rows)
    picks.push({ itemId: r.id, variantId: (await invoke("get_item", { id: r.id })).variations[0].file.id });
  const project = (await invoke("project_info")).id;
  await invoke("write_outfit", { project, id: null, revision: 0, name: "Kellner", picks });
  await nav(/^(Startseite|Home)$/);
  await nav("Showroom");
  await page.getByRole("tab", { name: /^(Produktbilder|Product pictures)$/ }).click();
  await page.locator(".outfit-choice", { hasText: "jbib" }).click();
  await page.getByRole("button", { name: /^(Alle Varianten|All variants)$/ }).click();
  await page.getByRole("checkbox", { name: /^STAR/ }).check();
  await settled();
  await shot("marketing-variants");
  await page.getByRole("button", { name: /^(Dienstbekleidung|Duty wear)$/ }).click();
  await page.locator(".outfit-choice", { hasText: "jbib" }).click();
  await page.locator(".outfit-choice", { hasText: "Kellner" }).click();
  await settled();
  await shot("marketing-outfit");
  await page.locator(".outfit-choice", { hasText: "Kellner" }).click();
  await page.locator(".outfit-choice", { hasText: "jbib" }).click();
  await page.getByRole("button", { name: /^(Freisteller|Cut-out)$/ }).click();
  await page.getByLabel(/^(Dateityp|File type)$/).selectOption("webp");
  await page.getByRole("checkbox", { name: /^(Ein Bild pro Variante|One image per variant)$/ }).check();
  await settled();
  await shot("marketing-cutout");
  await page.getByRole("button", { name: /^(Exportieren|Export) \(1\)$/ }).click();
  await page.getByText(/4 (Bilder gespeichert|images saved)/).first().waitFor({ timeout: 15000 });
  assert.equal((await readdir(out)).filter((f) => f.endsWith(".webp")).length, 4);
  await page.getByRole("button", { name: /^(Exportieren|Export) \(1\)$/ }).click();
  await page.locator(".outfit-actions").getByRole("button", { name: /^(Abbrechen|Cancel)$/ }).click();
  await page.getByText(/^(Abgebrochen|Cancelled)/).first().waitFor();
  assert((await readdir(out)).filter((f) => f.endsWith(".webp")).length < 8);

  await nav(/^(Kleidung|Clothing)$/);
  await page.locator(".gallery-open").first().click();
  await page.getByRole("tab", { name: /^(Textur|Texture)$/ }).click();
  await page.getByRole("button", { name: /Texture Studio/ }).last().click();
  await page.getByRole("button", { name: /^(Ebenen|Layers|Mit Ebenen|Edit layers)/ }).first().click();
  await page.getByRole("checkbox", { name: "UV" }).check();
  await page.waitForFunction(() => {
    const c = document.querySelector("[data-testid=uv]");
    return c && c.getContext("2d").getImageData(0, 0, c.width, c.height).data.some((v) => v);
  });
  await shot("uv");
  console.log("ok", files, (await stat(join(out, files[0]))).size);
} catch (e) {
  await shot("failed");
  throw e;
} finally {
  await browser.close();
}
