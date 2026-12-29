// Optional online Windows smoke test. Never installs the packages.
import {chromium} from "playwright-core";
import assert from "node:assert/strict";
import {stat,mkdtemp} from "node:fs/promises";
import {join,resolve} from "node:path";
const browser=await chromium.connectOverCDP("http://127.0.0.1:9331");
const watchdog=setTimeout(()=>process.exit(2),120000);
watchdog.unref();
const page=browser.contexts()[0].pages()[0];
const call=(cmd,args={})=>page.evaluate(([cmd,args])=>window.__TAURI_INTERNALS__.invoke(cmd,args),[cmd,args]);
try{
 await page.waitForSelector(".shell");
 if (await page.locator(".tour").isVisible()) await page.locator(".tour button").first().click();
 const state=await call("update_status");
 assert(state.catalog && !state.prefs.candidates);
 const versions=await call("update_versions");
 console.log("Catalog",versions);
 await page.getByRole("button",{name:/^(Einstellungen|Settings)$/}).click();
 await page.getByRole("button",{name:/^(Versionen laden|Load versions)$/}).click();
 await page.getByLabel(/^(Zielversion|Target version)$/).waitFor({timeout:30000});
 assert(versions.includes("0.3.0-rc.1") && versions.includes("0.2.9"));
 await call("update_channel",{candidates:true});
 assert((await call("update_status")).prefs.candidates);
 await call("update_check");
 console.log("Available",versions.join(","));
 const folder=await mkdtemp(resolve("../target/verify-switch-"));
 for(const target of (process.env.STAR_VERIFY_VERSIONS||"0.3.0-rc.1,0.2.9").split(",")){
   const save=join(folder,target+".exe");
   await call("update_switch",{target,save});
   assert((await stat(save)).size>1000000);
   await assert.rejects(call("update_switch",{target,save}));
   console.log("Signature verified",target,save);
 }
 await call("update_channel",{candidates:false});
 assert(!(await call("update_status")).prefs.candidates);
} catch(e){console.error(e,(await page.locator("body").innerText()).slice(0,600));process.exitCode=1}
finally{await browser.close()}
