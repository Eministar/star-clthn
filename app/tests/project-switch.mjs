// Run only with an isolated debug build (STAR_TEST_DATA_DIR).
import { chromium } from "playwright-core";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import assert from "node:assert/strict";

const browser = await chromium.connectOverCDP("http://127.0.0.1:9331");
const page = browser.contexts()[0].pages()[0];
page.setDefaultTimeout(7500);
const btn = name => page.getByRole("button", { name, exact: true });
const call = (cmd, args = {}) => page.evaluate(([cmd,args]) => window.__TAURI_INTERNALS__.invoke(cmd,args), [cmd,args]);
const root = await mkdtemp(join(tmpdir(),"star-projects-"));
const errors = [];
page.on("pageerror", e => errors.push(e.message));
try {
  await page.waitForSelector(".shell");
  if (await page.locator(".tour").isVisible()) await page.locator(".tour button").first().click();
  assert.equal(await call("project_info"), null);
  const a = await call("create_project", { parent: root, name: "First" });
  await call("close_project");
  await page.reload();
  await btn(/^(Leeres Projekt anlegen|Create empty project)$/).click();
  const inputs = page.getByRole("dialog").locator("input");
  await inputs.first().fill("Second");
  await inputs.last().fill(root);
  await btn(/^(Erstellen|Create)$/).click();
  await page.locator(".nav strong").filter({hasText:"Second"}).waitFor();
  const b = await call("project_info");
  assert.equal(b.name,"Second");
  const projects = () => btn(/^(Projekt verwalten|Manage project)/).click();
  const active = name => page.locator(".active-project").filter({hasText: name}).waitFor();
  const recent = name => page.locator(".project-target").filter({hasText:name});
  await btn(/^(Startseite|Home)$/).click();
  await recent("First").waitFor();
  assert.equal(await recent("Second").count(),0);
  await recent("First").click();
  await active("First");
  await page.locator(".nav strong").filter({hasText:"First"}).waitFor();
  assert.equal((await call("project_info")).id,a.id);
  await projects();
  await btn(/^(Startseite|Home)$/).click();
  await recent("Second").waitFor();
  assert.equal(await recent("First").count(),0);
  await recent("Second").press("Enter");
  await active("Second");
  assert.equal((await call("project_info")).id,b.id);
  await projects();
  await btn(/^(Projekt schließen|Close project)$/).click();
  await recent("Second").waitFor();
  assert.equal(await call("project_info"),null);
  assert.deepEqual(errors,[]);
  console.log("Created and opened, switched from Home, closed, no duplicates.");
} catch (e) {
  console.error((await page.locator("body").innerText()).slice(0,500));
  throw e;
} finally {
  await browser.close();
  await rm(root,{recursive:true,force:true,maxRetries:3});
}
