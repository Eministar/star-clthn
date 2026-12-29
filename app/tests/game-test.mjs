// Run against an isolated debug instance (see outfit-layers.mjs). STAR_PREVIEW_SAMPLES points to a pack copy.
import assert from "node:assert/strict";
import { mkdtemp } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { chromium } from "playwright-core";

const browser = await chromium.connectOverCDP("http://127.0.0.1:9331");
const page = browser.contexts()[0].pages()[0];
page.setDefaultTimeout(8000);
const invoke = (cmd, args = {}) => page.evaluate(([c, a]) => window.__TAURI_INTERNALS__.invoke(c, a), [cmd, args]);
const nav = (name) => page.locator(".nav").getByRole("button", { name }).click();
const shot = (name) => process.env.STAR_SHOTS && page.screenshot({ path: join(process.env.STAR_SHOTS, name + ".png") });
try {
  await page.waitForSelector(".shell");
  if (await page.locator(".tour").isVisible()) await page.locator(".tour button").first().click();
  await page.setViewportSize({ width: 1280, height: 860 });
  await shot("home");
  assert.equal(await page.locator(".nav").getByText("Discord").count(), 1);

  const parent = await mkdtemp(join(tmpdir(), "star-game-"));
  await invoke("create_project", { parent, name: "Game Test" });
  const job = await invoke("start_import", { paths: [resolve(process.env.STAR_PREVIEW_SAMPLES)] });
  for (let i = 0; (await invoke("list_jobs")).find((j) => j.id === job)?.status !== "completed"; i++) {
    assert(i < 100, "import");
    await delay(200);
  }
  await page.reload();
  await nav(/Outfit/);
  await page.locator(".outfit-choice:not([disabled])").first().click();
  const button = page.getByRole("button", { name: /^(In FiveM testen|Test in FiveM)$/ });
  await button.click();
  // Without a session the button leads to the Inspector instead of failing silently.
  await page.getByRole("button", { name: /^(Lokale Sitzung starten|Start local session)$/ }).click();
  await page.getByRole("button", { name: /^(Sitzung beenden|End session)$/ }).waitFor();
  await nav(/Outfit/);
  await page.locator(".outfit-choice:not([disabled])").first().click();
  await button.click();
  await page.getByText("/starinspect apply").first().waitFor();
  await shot("queued");
  const { pending } = await invoke("inspector_control", { action: "status" });
  assert.equal(pending.action, "apply");
  assert.equal(pending.parts.length, 1);
  console.log("ok", JSON.stringify(pending.parts[0]));
} finally {
  await invoke("inspector_control", { action: "stop" }).catch(() => {});
  await browser.close();
}
