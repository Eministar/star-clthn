// Opt-in Windows smoke test with a fresh STAR_TEST_DATA_DIR.
import {chromium} from "playwright-core";
import {cp, mkdtemp, mkdir, writeFile, readdir, readFile, rm} from "node:fs/promises";
import {join} from "node:path";
import {tmpdir} from "node:os";
import {setTimeout as delay} from "node:timers/promises";
import assert from "node:assert/strict";
const browser=await chromium.connectOverCDP("http://127.0.0.1:9331");
const page=browser.contexts()[0].pages()[0];
const call=(cmd,args={})=>page.evaluate(([cmd,args])=>window.__TAURI_INTERNALS__.invoke(cmd,args),[cmd,args]);
const root=await mkdtemp(join(tmpdir(),"star-sync-app-"));
const local=join(root,"local"),remote=join(root,"remote");
try {
 await page.waitForSelector(".shell");
 if (await page.locator(".tour").isVisible()) await page.locator(".tour button").first().click();
 assert.equal(await call("project_info"),null);
 if(process.env.STAR_OLD_PROJECT){
   const path=join(root,"migration");
   await cp(process.env.STAR_OLD_PROJECT,path,{recursive:true});
   const before=JSON.parse(await readFile(join(path,"project.json"),"utf8"));
   for(let i=0;i<2;i++){
     await call("open_project",{path});
     assert.equal((await call("project_info")).id,before.id);
     await call("close_project");
   }
   console.log("Prior project opened twice with unchanged ID");
 }
 for(const d of [local,remote]) {
   await mkdir(d);
   await writeFile(join(d,"fxmanifest.lua"),"fx_version 'cerulean'");
 }
 await writeFile(join(local,"new.ymt"),"metadata");
 await writeFile(join(local,"feet.ytd"),"texture");
 await call("create_project",{parent:root,name:"Safe Sync QA"});
 const {id}=await call("sync_add_link",{name:"Smoke",local,remote});
 await page.reload();
 await page.getByRole("button",{name:/^(Projekt verwalten|Manage project)/}).first().click({timeout:8000});
 await page.getByRole("button",{name:"Safe Sync",exact:true}).click({timeout:8000});
 await page.getByText(/2 neu|2 new/).first().waitFor({timeout:8000});
 const plan=await call("safe_plan",{id,resolve:[],probe:true});
 assert.equal(plan.added.length,2);
 assert.equal(plan.hardlinks,true);
 const job=await call("safe_stage",{id,resolve:[],digest:plan.digest});
 for(let i=0;i<80;i++){
   const j=(await call("list_jobs")).find(x=>x.id===job);
   if(j?.status==="completed")break;
   assert.equal(j?.status,"running");
   await delay(100);
 }
 const result=await call("safe_plan",{id,resolve:[],probe:false});
 assert.equal(result.phase,"pending");
 assert.deepEqual(await readdir(remote),["fxmanifest.lua"]);
 assert.equal(await readFile(join(remote,"fxmanifest.lua"),"utf8"),"fx_version 'cerulean'");
 await page.getByRole("button",{name:"Safe Sync",exact:true}).click();
 await page.getByText(/Aktivierung ausstehend|awaiting activation/).first().waitFor({timeout:7000});
 console.log("Safe Sync UI + IPC + pending + active tree unchanged OK");
 await call("close_project");
} catch(e) {console.error((await page.locator("body").innerText()).slice(0,600));throw e}
finally { await browser.close(); await rm(root,{recursive:true,force:true,maxRetries:3}); }

