// An assistant connects over stdio like a real client, the live window opens and shows its work.
// STAR_EXE: debug build, STAR_PREVIEW_SAMPLES: a pack; only a copy is changed. Uses CDP port 9331 of the window.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { cp, mkdir, mkdtemp, readdir, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { setTimeout as delay } from "node:timers/promises";
import { chromium } from "playwright-core";

const dir = await mkdtemp(join(tmpdir(), "star-live-")), data = join(dir, "data"), pack = join(dir, "pack");
await cp(resolve(process.env.STAR_PREVIEW_SAMPLES), pack, { recursive: true });
await mkdir(data);
await writeFile(join(data, "settings.json"), JSON.stringify({ language: "de", mcp: { permission: "edit", allowedFolders: [dir] } }));
const env = { ...process.env, WEBVIEW2_USER_DATA_FOLDER: join(dir, "webview"), WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: "--remote-debugging-port=9331" };
const server = spawn(process.env.STAR_EXE, ["--mcp-stdio", "--data-dir", data], { env, stdio: ["pipe", "pipe", "ignore"] });
const waiting = new Map();
let next = 0;
createInterface({ input: server.stdout }).on("line", (l) => { const m = JSON.parse(l); waiting.get(m.id)?.(m); });
const rpc = (method, params) => new Promise((done) => {
  waiting.set(++next, done);
  server.stdin.write(JSON.stringify({ jsonrpc: "2.0", id: next, method, params }) + "\n");
});
const raw = async (name, args = {}) => (await rpc("tools/call", { name, arguments: args })).result;
const tool = async (name, args) => {
  const r = await raw(name, args);
  assert(!r.isError, `${name}: ${r.content[0].text}`);
  return r;
};
const textures = async () => (await readdir(pack, { recursive: true })).filter((f) => f.endsWith(".ytd")).length;
const listening = () => fetch("http://127.0.0.1:9331/json").then(() => true, () => false);
let browser;
try {
  await rpc("initialize", { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "Test-KI", version: "1" } });
  assert(!(await listening()), "connecting alone opens nothing");
  await tool("create_project", { parentDir: dir, name: "Live" });
  for (let i = 0; !(await listening()); i++) { assert(i < 60, "the first step opens the window"); await delay(250); }
  browser = await chromium.connectOverCDP("http://127.0.0.1:9331");
  const page = browser.contexts()[0].pages()[0], errors = [];
  page.setDefaultTimeout(20000);
  page.on("pageerror", (e) => errors.push(e.message));
  const shot = (name) => process.env.STAR_SHOTS && page.screenshot({ path: join(process.env.STAR_SHOTS, `live-${name}.png`) });
  await page.getByText("Test-KI").waitFor();
  await tool("import_clothing", { paths: [pack], wait: true, timeoutSeconds: 60 });
  const items = (await tool("list_clothing")).structuredContent.rows;
  const item = items[Number(process.env.STAR_ITEM ?? 1)].id;
  await tool("get_clothing", { itemId: item });
  await page.locator(".ai-live canvas").first().waitFor();

  const logo = join(dir, "logo.png");
  const url = await page.evaluate(() => {
    const c = Object.assign(document.createElement("canvas"), { width: 600, height: 300 }), x = c.getContext("2d");
    x.fillStyle = "#e6007a"; x.fillRect(0, 0, 600, 300); x.fillStyle = "#fff"; x.font = "bold 200px Arial"; x.textAlign = "center"; x.fillText("STAR", 300, 220);
    return c.toDataURL();
  });
  await writeFile(logo, Buffer.from(url.split(",")[1], "base64"));
  const count = await textures();
  const image = { kind: "image", path: logo, width: 90 }, text = { kind: "text", text: "SECURITY", view: "back", y: 30, width: 200, color: "#ffee00" };

  // The picture is carried across the window while the assistant waits.
  const first = tool("design_clothing", { itemId: item, elements: [image] });
  await page.waitForFunction(() => getComputedStyle(document.querySelector(".ai-ghost")).display === "block", null, { polling: 20 });
  await delay(350);
  await shot("carry");
  let r = await first;
  console.log("first element:", r.structuredContent.notes);
  assert.equal(r.content.filter((c) => c.type === "image").length, 1);
  await shot("placed");
  await writeFile(join(process.env.STAR_SHOTS ?? dir, "live-answer.png"), Buffer.from(r.content.find((c) => c.type === "image").data, "base64"));

  // A longer list keeps what is there and only adds the rest.
  const started = Date.now();
  r = await tool("design_clothing", { itemId: item, elements: [image, text] });
  console.log("second element:", Date.now() - started, "ms", r.structuredContent.notes);
  assert.equal(r.content.filter((c) => c.type === "image").length, 2);
  await shot("back");
  assert.equal(await textures(), count, "designing alone changes nothing in the pack");

  // Refusals reach the assistant and the window.
  const outside = await raw("design_clothing", { itemId: item, elements: [{ kind: "image", path: resolve("/outside.png") }] });
  assert(outside.isError);
  await page.locator('.ai-live li[data-state="failed"]').waitFor();

  // Saving goes through the plan and its confirmation like before.
  const plan = (await tool("preview_add_texture_variation", { itemId: item, files: [r.structuredContent.stagedFile] })).structuredContent;
  assert.equal(await textures(), count);
  assert((await raw("apply_variant_change", { planId: plan.planId, confirmationToken: "wrong" })).isError, "needs the right token");
  await tool("apply_variant_change", { planId: plan.planId, confirmationToken: plan.confirmationToken, wait: true, timeoutSeconds: 60 });
  assert.equal(await textures(), count + 1);
  await delay(500);
  await shot("steps");
  assert.deepEqual(errors, []);

  // The client must be able to end the server while the window stays open.
  const closed = new Promise((done) => server.once("close", done));
  server.stdin.end();
  assert.notEqual(await Promise.race([closed, delay(8000, "open")]), "open", "the window must not hold the pipes of the server");
  assert(await listening(), "the window stays for reading");
  console.log("Live window passed.");
} catch (e) {
  if (browser) await browser.contexts()[0].pages()[0]?.screenshot({ path: join(process.env.STAR_SHOTS ?? dir, "live-fail.png") }).catch(() => {});
  throw e;
} finally {
  server.kill();
  // Only the window of this test: found by its data folder.
  execFileSync("powershell", ["-NoProfile", "-Command", `Get-CimInstance Win32_Process -Filter "Name='star-clothing-app.exe'" | Where-Object { $_.CommandLine -like '*${dir}*' } | ForEach-Object { taskkill /PID $_.ProcessId /T /F }`]);
  await delay(1500);
  await rm(dir, { recursive: true, force: true, maxRetries: 5, retryDelay: 500 }).catch((e) => console.log("left behind:", e.message));
}
process.exit(0);
