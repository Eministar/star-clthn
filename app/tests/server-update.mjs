// Run against an isolated debug instance. Works on generated files in a temporary folder only.
import assert from "node:assert/strict";
import { link, mkdir, mkdtemp, readFile, rm, stat, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { chromium } from "playwright-core";

const browser = await chromium.connectOverCDP("http://127.0.0.1:9331");
const page = browser.contexts()[0].pages()[0];
page.setDefaultTimeout(10000);
const invoke = (cmd, args = {}) => page.evaluate(([c, a]) => window.__TAURI_INTERNALS__.invoke(c, a), [cmd, args]);
const shot = (name) => process.env.STAR_SHOTS && page.screenshot({ path: join(process.env.STAR_SHOTS, name + ".png") });
const root = await mkdtemp(join(tmpdir(), "star-update-"));
const [build, server] = [join(root, "build"), join(root, "server", "pack")];
const put = async (path, text) => { await mkdir(dirname(path), { recursive: true }); await writeFile(path, text); };
const read = (f) => readFile(join(server, f), "utf8");
const files = ["stream/a.ytd", "shop.meta", "stream/z.ymt"];
try {
  for (const d of [build, server]) await put(join(d, "fxmanifest.lua"), "fx_version 'cerulean'");
  for (const f of files) { await put(join(build, f), "new " + f); await put(join(server, f), "old " + f); }
  await put(join(build, "stream/added.ydd"), "added");
  await put(join(server, "stream/server.ytd"), "server only");
  await link(join(server, "stream/a.ytd"), join(root, "cache"));

  await page.reload();
  await page.waitForSelector(".shell");
  if (await page.locator(".tour").isVisible()) await page.locator(".tour button").first().click();
  await page.setViewportSize({ width: 1280, height: 900 });
  await page.locator(".nav").getByRole("button", { name: /^(Projekt verwalten|Manage project)/ }).click();
  await page.getByRole("button", { name: /^(Sicher auf Server aktualisieren|Update server safely)$/ }).first().click();
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("textbox").nth(0).fill(build);
  await dialog.getByRole("textbox").nth(1).fill(server);
  const go = dialog.getByRole("button", { name: /^(Jetzt aktualisieren|Update now)$/ });
  assert(await go.isDisabled(), "no update without a preview");
  await dialog.getByRole("button", { name: /^(Vergleichen|Compare)$/ }).click();
  await dialog.getByText(/^1 (neu|new) · 3 (geändert|changed) · 1 (unverändert|unchanged) · 1 /).waitFor();
  await shot("server-plan");
  assert.equal(await read("shop.meta"), "old shop.meta", "preview changes nothing");
  await go.click();
  await dialog.getByText(/nach dem nächsten Serverneustart|after the next server restart/).waitFor();
  await shot("server-done");
  for (const f of files) assert.equal(await read(f), "new " + f);
  assert.equal(await read("stream/added.ydd"), "added");
  assert.equal(await read("stream/server.ytd"), "server only");
  assert.equal(await readFile(join(root, "cache"), "utf8"), "old stream/a.ytd");
  await assert.rejects(stat(join(server, "_tmp")));

  // As after a crash: the last file is still old and the manifest is open.
  const [{ backupDir }] = await invoke("change_history", { kind: "server-update" });
  const manifest = join(backupDir, "changes.json");
  await writeFile(manifest, JSON.stringify({ ...JSON.parse(await readFile(manifest, "utf8")), completed: false }));
  await writeFile(join(server, "stream/z.ymt"), "old stream/z.ymt");
  await page.reload();
  const found = page.getByRole("dialog").getByTestId("interrupted");
  await found.getByText(/gemischter Stand|mixed/).waitFor();
  await delay(300);
  await shot("server-interrupted");
  await found.getByRole("button", { name: /^(Zurücksetzen|Reset)$/ }).click();
  await page.getByText(/wieder auf dem alten Stand|back in its previous state/).waitFor();
  for (const f of files) assert.equal(await read(f), "old " + f);
  await assert.rejects(stat(join(server, "stream/added.ydd")));
  assert.equal((await invoke("server_interrupted")).length, 0);
  await page.getByRole("dialog").getByRole("button", { name: /^(Schließen|Close)$/ }).click();
  console.log("ok");
} finally {
  await browser.close();
  await rm(root, { recursive: true, force: true, maxRetries: 3 });
}
