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
  if (await page.locator(".tour").isVisible()) await page.locator(".tour button").first().click();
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
  await btn(/^(Kleidung|Clothing)$/).click();
  const tiles = page.locator(".gallery-open");
  await tiles.nth(1).waitFor();
  await tiles.nth(0).click({ modifiers: ["Control"] });
  await tiles.nth(1).click({ modifiers: ["Control"] });
  assert.equal(await page.locator('.gallery-open[aria-pressed="true"]').count(), 2);
  await btn("PNG").click();
  await btn(/^(Alle Varianten exportieren|Export all variants)/).waitFor();
  await page.keyboard.press("Escape");
  await page.locator('.nav-item[data-page="outfits"]').click();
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
  if (process.env.STAR_INSPECTOR_TEST) {
    const control=(action,input)=>invoke("inspector_control",{action,input});
    const {token}=await control("start");
    try {
      const queued=await control("queue",{action:"check",photo:false,picks:outfit.picks,projectId:project.id});
      const post=(route,data,key=token)=>fetch("http://127.0.0.1:47946/"+route,{method:"POST",headers:{authorization:"Bearer "+key},body:JSON.stringify(data)});
      const request={action:"check",photo:false};
      assert.equal((await post("next",request,"wrong")).status,403);
      assert.equal((await post("next",{...request,action:"apply"})).status,409);
      const sent=await (await post("next",request)).json();
      assert.equal(sent.id,queued.id);
      assert.equal(sent.parts.length,2);
      const sample={id:sent.id,status:"invalid_variation",gender:"female",failedPart:1};
      assert.equal((await post("result",sample)).status,200);
      assert.equal((await post("result",sample)).status,409);
      assert.equal((await control("status")).report.failedPart,1);
      console.log("Inspector loopback passed.");
    } finally {await control("stop");}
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
      if(gender==="female")for (const part of base){
        const ids = new Set();
        for(const m of part.geometry.meshes) {
          const buf=Buffer.from(m.skin,"base64");
          for(let k=0;k<buf.length;k+=8)for(let j=0;j<4;j++) if(buf[k+4+j])ids.add(buf[k+j]);
        }
        if(part.slot==="uppr" || part.slot==="lowr") assert(ids.size>3,part.slot+" has only "+ids.size+" weighted bone(s)");
      }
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
    const pose = page.getByTestId("pose");
    await bones.click();
    await pose.selectOption("t");
    await delay(1500);
    if(process.env.STAR_PREVIEW_SCREENSHOTS) await page.screenshot({path:join(process.env.STAR_PREVIEW_SCREENSHOTS,"t-pose.png")});
    await bones.click();
    await pose.selectOption("walk");
    await delay(800);
    if(process.env.STAR_PREVIEW_SCREENSHOTS) await page.screenshot({path:join(process.env.STAR_PREVIEW_SCREENSHOTS,"walk.png")});
    await btn("Play").click();
    await page.waitForFunction(()=> document.querySelector('[data-testid="frame"]')?.innerText !== "0/60");
    await btn("Pause").click();
    await page.getByLabel("Frame",{exact:true}).fill("15");
    assert.equal(await page.getByTestId("frame").innerText(), "15/60");
    await pose.selectOption("bind");
    await btn("Clipping").click();
    await report.waitFor();
    console.log("Legacy",status.count,await report.innerText());
    if(process.env.STAR_PREVIEW_SCREENSHOTS)await page.screenshot({path:join(process.env.STAR_PREVIEW_SCREENSHOTS,"freemode.png")});
  }
  await btn(/^(Kleidung|Clothing)$/).click();
  await btn(/^(Packs & Ordner|Packs & folders)$/).click();
  await page.locator("summary").filter({ hasText: resource.resourceName }).first().click();
  await btn("Streaming").click();
  await page.getByTestId("streaming-results").waitFor();
  const stats=(await invoke("list_jobs")).find(j=>j.kind==="streaming").result;
  assert.equal(stats.items,2);
  assert(stats.estimatedGeometryBytes>0 && stats.estimatedTextureBytes>0, JSON.stringify(stats));
  assert.equal(stats.incomplete,0);
  assert(stats.top.every(i=>i.models.length===1 && Object.keys(i.models[0][1].lods).length));
  console.log("Streaming estimates", stats.estimatedGeometryBytes, stats.estimatedTextureBytes);
  await page.locator("summary").filter({ hasText: outfit.document.parts[0].collection + " ·" }).first().click();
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
  await btn(/^(Weitere Anzeigeoptionen|More display options)$/).click();
  await page.getByText(/Materialtest ·|Material test ·/).click();
  const hideMaterial = page.getByText(/^(Material ausblenden|Hide material)$/);
  await hideMaterial.click();
  await page.getByText("Original", { exact: true }).click();
  await btn(/^(Alle zurücksetzen|Reset all)$/).click();
  await page.keyboard.press("Escape");
  await page.locator(".preview-edit-actions button").filter({ hasText: "Texture Studio" }).click();
  await btn(/^(Layer editor|Ebeneneditor)$/).click();
  await page.locator(".model-canvas canvas").waitFor();
  await btn("Text").click();
  await btn(/^(Mehr|More)$/).click();
  await page.getByRole("menuitem", { name: /^(Kreis einfügen|Insert circle)$/ }).click();
  await (await import("./test-paint.mjs")).testPaint(page);
  await btn(/^(Mehr|More)$/).click();
  await page.getByRole("menuitem", { name: /^(Entwurf speichern|Save draft)$/ }).click();
  await btn("← Studio").click();
  await btn(/^(Layer editor|Ebeneneditor)$/).click();
  await btn(/^(Mehr|More)$/).click();
  await page.getByRole("menuitem", { name: /^(Entwurf öffnen|Open draft)$/ }).click();
  await btn(/^(Kreis|Circle) 2$/).waitFor();
  await btn("Text 1").waitFor();
  const before = await invoke("studio_info");
  assert(before.path.includes("^feet_diff_000_"));
  const t = before.textures[0];
  await page.locator(".layer-editor[data-ready=true]").waitFor();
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
