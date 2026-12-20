// Run on a disposable WebView2 instance launched with a single clothing path.
import {chromium} from "playwright-core";
import assert from "node:assert/strict";
import {join} from "node:path";
const browser=await chromium.connectOverCDP("http://127.0.0.1:9332");
try {
 const page=browser.contexts()[0].pages()[0];
 page.setDefaultTimeout(15000);
 const invoke=(cmd,args={})=>page.evaluate(([cmd,args])=>window.__TAURI_INTERNALS__.invoke(cmd,args),[cmd,args]);
 await page.getByTestId("pack-summary").waitFor();
 const name=(await invoke("app_info")).quickPath.split(/[\\/]/).pop();
 const list=await invoke("list_items",{filter:{},offset:0,limit:100});
 console.log(name,list.total,list.rows.map(x=>[x.slotCode,x.textureCount,x.hasModel]),await page.getByTestId("pack-summary").innerText());
 if(process.env.STAR_EXPECT_VARIANTS){
   assert.equal(list.total,2);
   assert(list.rows.every(r=>r.hasModel));
   assert.equal(list.rows.reduce((s,x)=>s+x.textureCount,0),Number(process.env.STAR_EXPECT_VARIANTS));
   await page.locator(".gallery-picture img").nth(1).waitFor();
   await page.locator(".gallery-open").first().click();
 } else {
   assert.equal(list.total,1);
 }
 await page.locator(".clothing-preview").waitFor();
 await page.locator(".clothing-preview canvas, .clothing-preview img").first().waitFor();
 if(process.env.STAR_PREVIEW_SCREENSHOTS)await page.screenshot({path:join(process.env.STAR_PREVIEW_SCREENSHOTS,name+".png")});
} catch(e){console.error((await browser.contexts()[0].pages()[0].locator("body").innerText()).slice(0,350));throw e}
finally { await browser.close(); }
