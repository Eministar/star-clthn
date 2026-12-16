// Opt-in Windows/WebView2 smoke test using a running development app and local GTA fixtures.
import { readFile, readdir } from "node:fs/promises";
import assert from "node:assert/strict";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { basename, join, resolve } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { chromium } from "playwright-core";

const source = process.env.STAR_PREVIEW_SAMPLES;
assert(source, "Set STAR_PREVIEW_SAMPLES to a small FiveM pack with female feet_000 and teef_000.");
const browser = await chromium.connectOverCDP(process.env.STAR_PREVIEW_CDP ?? "http://localhost:9331");
const context = browser.contexts()[0];
const page = context.pages().find((tab) => !tab.url().includes("#clothing-preview/"));
assert(page, "The main app WebView was not found.");
const invoke = (command, args = {}) =>
  page.evaluate(([cmd, payload]) => window.__TAURI_INTERNALS__.invoke(cmd, payload), [command, args]);
const btn = (label) => page.getByRole("button", { name: label, exact: true });
const dir = await mkdtemp(join(tmpdir(), "star-preview-e2e-"));
const errors = [];
page.on("pageerror", (error) => errors.push(error.message));
let project;
try {
  await page.waitForFunction(() => !!document.querySelector(".shell"));
  if (process.env.STAR_PREVIEW_SCREENSHOTS) await page.emulateMedia({ colorScheme: "dark" });
  assert.equal(await invoke("project_info"), null, "Run this test in a fresh app instance.");
  project = await invoke("create_project", { parent: dir, name: "Preview Test" });
  const job = await invoke("start_import", { paths: [resolve(source)] });
  for (let attempt = 0; ; attempt++) {
    const status = (await invoke("list_jobs")).find((item) => item.id === job)?.status;
    if (status === "completed") break;
    assert(
      attempt < 150 && status !== "failed" && status !== "cancelled",
      "Sample pack import did not complete.",
    );
    await delay(200);
  }
  page.setDefaultTimeout(7500);
  const snapshot = async () =>
    Promise.all(
      (await readdir(join(source, "stream"))).sort().map((file) => readFile(join(source, "stream", file))),
    );
  const initial = await snapshot();
  await page.reload();
  await btn(/^(3D Preview|3D-Vorschau)$/).click();
  const tiles = page.locator(".gallery-open");
  await tiles.nth(1).waitFor();
  await tiles.nth(0).click({ modifiers: ["Control"] });
  await tiles.nth(1).click({ modifiers: ["Control"] });
  assert.equal(await page.locator('.gallery-open[aria-pressed="true"]').count(), 2);
  await btn("PNG").click();
  await btn(/^(Alle Varianten exportieren|Export all variants)/).waitFor();
  await page.keyboard.press("Escape");
  await btn("Outfit Studio").click();
  const [resource] = await invoke("list_sources");
  if (resource.manifestKind !== "none") {
    const zip = { project: project.id, sources: [resource.id], path: join(dir, "test.zip") };
    const count = await invoke("export_resources", zip);
    assert.equal(count, resource.files + 1);
    await assert.rejects(invoke("export_resources", zip));
  }
  const items = page.locator(".page button").filter({ hasText: resource.resourceName });
  await items.nth(0).click();
  await items.nth(1).click();
  await page.getByPlaceholder("Name", { exact: true }).fill("QA");
  await btn(/^(Save|Speichern)$/).click();
  await page.waitForFunction(
    async () => (await window.__TAURI_INTERNALS__.invoke("list_outfits")).length === 1,
  );
  const [outfit] = await invoke("list_outfits");
  assert.deepEqual(outfit.document.parts.map((p) => p.slot).sort(), ["feet", "teef"]);
  for (const pick of outfit.picks) {
    const detail = await invoke("get_item", { id: pick.itemId });
    assert(
      detail.variations.some(
        (v) =>
          v.file.id === pick.variantId && v.file.absPath.includes("^" + detail.item.slotCode + "_diff_000_"),
      ),
    );
  }
  await btn("Clipping").click();
  const report = page.getByTestId("crossings");
  await report.waitFor();
  assert.match(await report.innerText(), /^0 (Schnittlinien|crossings)/);
  assert.match(await report.innerText(), /[1-9]\d* (Dreiecke|triangles)/);
  if(process.env.STAR_LEGACY_TEST){
    const status=await invoke("legacy_status");
    assert(status.available&&status.count>0);
    for(const gender of ["male","female"]){
      const base=await invoke("freemode",{body:{gender,torso:0,skin:0,exclude:[]}});
      assert.equal(base.length,6);
      const alternate = await invoke("freemode", { body: { gender, head: 2, hair: 3, torso: 4, exclude: ["feet","lowr","jbib"] } });
      assert.deepEqual(alternate.map(p=>p.model), ["head_002_r.ydd","hair_003_u.ydd","uppr_004_r.ydd"]);
      assert(alternate.every(p=>Object.keys(p.maps.images).length>0));
      assert(base.every(p=>p.geometry.meshes.length>0&&Object.keys(p.maps.images).length>0));
    }
    const shoes=(await invoke("list_items",{filter:{slotCode:"feet"},limit:1,offset:0})).rows[0];
    const d=await invoke("get_item",{id:shoes.id});
    const batch = async () => {
      const job = await invoke("batch_thumbnails", {
        project: project.id, ids: [shoes.id], variants: true, mode: "texture", out: dir,
      });
      for (let n = 0; n < 150; n++) {
        const state = (await invoke("list_jobs")).find(j => j.id === job);
        if (["completed","failed","cancelled"].includes(state?.status)) return state.status;
        await delay(200);
      }
      throw Error("Batch timeout");
    };
    assert.equal(await batch(), "completed");
    await report.waitFor();
    const exports = (await readdir(dir)).filter(file => file.endsWith(".png"));
    assert.equal(exports.length, d.variations.length);
    const file = join(dir, exports[0]);
    const original = await readFile(file);
    assert.equal(await batch(), "failed");
    assert.deepEqual(await readFile(file), original);
    assert.equal(await page.getByPlaceholder("Name", {exact:true}).inputValue(), "QA");
    const revision = async () => (await invoke("get_annotation", {id:shoes.id})).revision;
    const cover = {project:project.id, id:shoes.id, revision:await revision()};
    await invoke("set_cover", {...cover, file, clear:false});
    const thumb = variant => invoke("clothing_thumbnail", {itemId:shoes.id, mode:"auto", variant});
    assert.equal((await thumb(null)).kind,"custom");
    assert.notEqual((await thumb(d.variations[0].file.id)).kind,"custom");
    await assert.rejects(invoke("set_cover", {...cover, clear:true}));
    await invoke("set_cover", {...cover, revision:await revision(), clear:true});
    assert.notEqual((await thumb(null)).kind,"custom");
    for(const v of d.variations){
      const texture=await invoke("clothing_model_textures",{fileId:d.drawables[0].id,drawable:0,variant:v.file.id});
      assert(texture.materials.some(m=>m.externalDiffuse?.startsWith("feet_diff_")&&m.diffuse));
    }
    await page.getByText("Freemode",{exact:true}).click();
    await page.waitForFunction(()=>[...document.querySelectorAll("button")].some(b=>b.innerText==="Clipping"&&!b.disabled));
    await btn("Front").or(btn("Vorne")).first().click();
    if(process.env.STAR_PREVIEW_SCREENSHOTS){
      await delay(500);
      await page.screenshot({path:join(process.env.STAR_PREVIEW_SCREENSHOTS,"freemode-front.png")});
    }
    const bones = page.getByText(/^(Skelett|Skeleton)$/);
    await bones.click();
    await page.locator('[data-testid="joint-count"]:text-is("128")').waitFor();
    if (process.env.STAR_PREVIEW_SCREENSHOTS) await page.screenshot({path:join(process.env.STAR_PREVIEW_SCREENSHOTS,"skeleton.png")});
    await bones.click();
    await btn("Clipping").click();
    await report.waitFor();
    console.log("Legacy",status.count,await report.innerText());
    if(process.env.STAR_PREVIEW_SCREENSHOTS)await page.screenshot({path:join(process.env.STAR_PREVIEW_SCREENSHOTS,"freemode.png")});
  }
  await btn(/^(3D Preview|3D-Vorschau)$/).click();
  await btn("Resource Explorer").click();
  await page.locator("summary").filter({ hasText: resource.resourceName }).first().click();
  await page.locator("summary").filter({ hasText: outfit.document.parts[0].collection }).first().click();
  await page.getByRole("button", { name: /feet · 1 YDD · [1-9]\d* YTD/ }).click();
  await page.waitForFunction(() => document.querySelectorAll(".gallery-open").length === 1);
  await page.getByRole("searchbox").fill("feet_000");
  await page.waitForFunction(() => document.querySelectorAll(".gallery-open").length === 1);
  await page.locator(".gallery-open").dblclick();
  await btn("☆ Tags").click();
  const dialog = page.getByRole("dialog");
  await dialog.getByPlaceholder("FIB, Police").fill("FIB, Police");
  await dialog.getByText(/^(Favorit|Favorite)$/).click();
  await dialog.getByRole("button", { name: /^(Speichern|Save)$/ }).click();
  await dialog.waitFor({ state: "hidden" });
  const found = await invoke("list_items", {
    filter: { search: "tag:FIB favorite:true" },
    offset: 0,
    limit: 10,
  });
  assert.equal(found.total, 1);
  assert.equal(found.rows[0].slotCode, "feet");
  await btn(/Rendering (und Materialien|and materials)/).click();
  await page.getByText(/Materialtest ·|Material test ·/).click();
  const hideMaterial = page.getByText(/^(Material ausblenden|Hide material)$/);
  await hideMaterial.click();
  await page.getByText("Original", { exact: true }).click();
  await btn(/^(Alle zurücksetzen|Reset all)$/).click();
  await page.keyboard.press("Escape");
  await page.locator(".preview-edit-actions button").first().click();
  await btn(/^(Layer editor|Ebeneneditor)$/).click();
  await page.locator(".model-canvas canvas").waitFor();
  await btn("+ Text").click();
  await btn("+ ●").click();
  await btn(/^(Save layers|Ebenen speichern)$/).click();
  await btn("← Studio").click();
  await btn(/^(Layer editor|Ebeneneditor)$/).click();
  await page
    .locator(".page")
    .getByRole("button", { name: /^(Open|Öffnen)$/ })
    .click();
  await btn("ellipse 2").waitFor();
  await btn("text 1").waitFor();
  const before = await invoke("studio_info");
  assert(before.path.includes("^feet_diff_000_"));
  const t = before.textures[0];
  await page.waitForFunction(() =>
    [...document.querySelectorAll("button")].some(
      (b) => /Apply to Studio|Ins Studio/.test(b.innerText) && !b.disabled,
    ),
  );
  const apply = () =>
    page.evaluate(async (t) => {
      const canvas = document.querySelector("canvas[width='" + t.width + "'][height='" + t.height + "']");
      const blob = await new Promise((r) => canvas.toBlob(r));
      await window.__TAURI_INTERNALS__.invoke("studio_composite", {
        index: t.index,
        name: t.name,
        original: t.contentHash,
        png: Array.from(new Uint8Array(await blob.arrayBuffer())),
        options: {
          profile: "balanced",
          format: null,
          maxEdge: null,
          powerOfTwo: true,
          mipmaps: true,
          recompressDds: false,
          usage: 20,
        },
      });
    }, t);
  await apply();
  const after = await invoke("studio_info");
  assert(after.dirty);
  assert.notEqual(after.textures[0].contentHash, t.contentHash);
  assert.equal(await invoke("studio_undo"), true);
  assert.deepEqual((await invoke("studio_info")).textures, before.textures);
  await apply();
  const copy = join(dir, basename(before.path));
  const wrong = copy.replace("^feet_diff_", "^teef_diff_");
  await assert.rejects(invoke("studio_save", { path: wrong }));
  await assert.rejects(readFile(wrong), { code: "ENOENT" });
  await invoke("studio_save", { path: copy });
  const reopened = await invoke("studio_open", { path: copy });
  assert.equal(reopened.textures[0].contentHash, after.textures[0].contentHash);
  assert.deepEqual(await snapshot(), initial);
  assert.deepEqual(errors, []);
  console.log("Outfit and layer round-trip passed.");
} catch (error) {
  console.log(await page.locator("body").innerText(), errors);
  throw error;
} finally {
  if (project) {
    await invoke("close_project").catch(() => {});
    await invoke("forget_recent", { path: project.path }).catch(() => {});
  }
  await browser.close();
  await rm(dir, { recursive: true, force: true });
}
