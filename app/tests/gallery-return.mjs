// WebView2 smoke test. Use a fresh debug profile and a local YDD fixture.
import { chromium } from "playwright-core";
import { mkdir, mkdtemp, copyFile, rm } from "node:fs/promises";
import { join } from "node:path";
import { tmpdir } from "node:os";
import { setTimeout as delay } from "node:timers/promises";
import assert from "node:assert/strict";

const root = await mkdtemp(join(tmpdir(), "star-gallery-"));
const browser = await chromium.connectOverCDP("http://127.0.0.1:9331");
const page = browser.contexts()[0].pages()[0];
page.setDefaultTimeout(10000);
const call = (cmd, args = {}) => page.evaluate(([cmd,args]) => window.__TAURI_INTERNALS__.invoke(cmd,args), [cmd,args]);
const grid = page.locator(".clothing-gallery");
const back = page.locator(".clothing-back");
const errors = [];
page.on("pageerror", e => errors.push(e.message));
try {
  await page.waitForSelector(".shell");
  if (await page.locator(".tour").isVisible()) await page.locator(".tour button").first().click();
  assert.equal(await call("project_info"), null);
  const stream = join(root, "pack", "stream");
  await mkdir(stream, {recursive:true});
  for (let i=0; i<240; i++) {
    await copyFile(process.env.STAR_TEST_YDD, join(stream, "mp_f_freemode_01^feet_"+String(i).padStart(3,"0")+"_u.ydd"));
  }
  await call("create_project", {parent:root,name:"Gallery"});
  const job = await call("start_import", {paths:[join(root,"pack")]});
  for (let i=0;i<100;i++) {
    if ((await call("list_jobs")).find(x=>x.id===job)?.status==="completed") break;
    await delay(100);
  }
  assert.equal((await call("project_info")).items,240);
  await page.reload();
  await page.getByRole("button",{name:/^(Kleidung|Clothing)$/}).click();
  for (const [width,mode] of [[1350,"back"],[1350,"wide"],[920,"escape"]]) {
    await page.setViewportSize({width,height:780});
    await grid.locator(".gallery-open").first().waitFor();
    // Wait for ResizeObserver to repaginate the virtual grid before picking a tile.
    await page.waitForFunction(() => {
      const grid = document.querySelector(".clothing-gallery");
      const row = grid?.querySelector(".gallery-row");
      return row && row.childElementCount === Math.max(1, Math.floor(grid.clientWidth / (row.offsetHeight - 20)));
    });
    await grid.evaluate(el=>el.scrollTop=2413);
    await page.waitForFunction(()=>document.querySelector(".clothing-gallery").scrollTop===2413);
    await page.waitForFunction(()=> {
      const grid=document.querySelector(".clothing-gallery");
      return [...grid.querySelectorAll("[data-index]")].some(el=>{
        const top=el.getBoundingClientRect().top-grid.getBoundingClientRect().top;
        return +el.dataset.index>20 && top>5 && top<200;
      });
    });
    const index = await grid.evaluate(el => {
      const y = el.getBoundingClientRect().top;
      return [...el.querySelectorAll("[data-index]")].find(x => {
        const d=x.getBoundingClientRect().top-y;
        return d>5 && d<200;
      })?.dataset.index;
    });
    assert(Number(index)>20);
    const tile = grid.locator('[data-index="'+index+'"] .gallery-open');
    const before = (await tile.boundingBox()).y;
    await tile.click();
    await back.waitFor();
    await page.locator(".clothing-preview").waitFor();
    if (mode!=="escape") {
      await page.waitForFunction(()=>document.querySelector('.gallery-open[aria-pressed=true]'));
      assert(Math.abs((await tile.boundingBox()).y-before)<2);
    }
    if (mode==="wide") await page.locator(".clothing-toggle-list").click();
    if (mode==="back") await back.click();
    else await page.keyboard.press("Escape");
    await back.waitFor({state:"detached"});
    await page.waitForFunction(()=>document.activeElement?.classList.contains("gallery-open"));
    assert.equal(await grid.evaluate(el=>el.scrollTop),2413);
    assert(await tile.evaluate(el=>el===document.activeElement));
    console.log(mode, "tile", index, "scroll and focus restored");
  }
  if(await page.locator("nav button[aria-expanded=true]").count()) await page.locator("nav button[aria-expanded=true]").first().click();
  await page.waitForFunction(()=>document.querySelector("nav").clientWidth < 60);
  await page.setViewportSize({width:990,height:820});
  await page.getByRole("button",{name:/^(Kleidung|Clothing)$/}).click();
  await page.locator('select:has(option[value="compact"])').selectOption("compact");
  await page.locator(".list-row[role=button]").first().click();
  await back.waitFor();
  for (const width of [990, 960, 1250, 1440]) {
    await page.setViewportSize({width,height:820});
    await page.waitForFunction(()=>document.querySelector(".master").clientWidth > 0);
    const overflow = await page.locator(".master, .master [data-version], .list-header, .list-row").evaluateAll(nodes =>
      nodes.filter(n=>n.scrollWidth>n.clientWidth+1).map(n=>[n.className,n.scrollWidth,n.clientWidth]));
    assert.deepEqual(overflow,[]);
    if(width===990 && process.env.STAR_TEST_SHOTS) await page.screenshot({path:"../target/compact.png"});
  }
  console.log("No horizontal overflow in compact mode");
  await page.setViewportSize({width:995,height:810});
  const studio = page.locator('.nav-item[data-page="outfits"]');
  if (await studio.count()) {
    await studio.click();
    await page.locator(".outfit-choice").first().click();
    await page.locator(".outfit-part").waitFor();
    await page.locator(".outfit-host canvas").waitFor();
    await page.locator(".outfit-pager button").last().click();
    await page.locator(".outfit-choice").first().filter({hasText:"feet_040"}).waitFor();
    await page.locator(".outfit-pager").getByText("41–80 / 240").waitFor();
    for (const width of [995, 880, 780, 1330]) {
      await page.setViewportSize({width,height:810});
      const overflow = await page.locator(".outfit-page,.outfit-sidebar,.outfit-list,.outfit-stage,.outfit-pager").evaluateAll(nodes =>
        nodes.filter(n=>n.scrollWidth>n.clientWidth+1).map(n=>[n.className,n.scrollWidth,n.clientWidth]));
      assert.deepEqual(overflow,[]);
      await page.waitForFunction(()=> {
        const node=document.querySelector(".outfit-stage");
        return node.scrollHeight<=node.clientHeight+1;
      });
      if(process.env.STAR_TEST_SHOTS) await page.screenshot({path:"../target/outfit-"+width+".png"});
    }
    await page.locator(".outfit-part button").click();
    assert.equal(await page.locator(".outfit-part").count(),0);
    console.log("Outfit catalog, paging, add/remove and responsive layout OK");
  }
  assert.deepEqual(errors,[]);
  await call("close_project");
} catch(e) {
  console.error((await page.locator("body").innerText()).slice(0,350));
  throw e;
} finally {
  await browser.close();
  await rm(root,{recursive:true,force:true,maxRetries:3});
}
