// Run against an isolated debug instance. STAR_PREVIEW_SAMPLES points to a clothing pack; only a temporary copy is used.
import assert from "node:assert/strict";
import { copyFile, mkdtemp, readdir, readFile, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { chromium } from "playwright-core";

const browser = await chromium.connectOverCDP("http://127.0.0.1:9331");
const page = browser.contexts()[0].pages()[0];
page.setDefaultTimeout(10000);
const shot = (name) => process.env.STAR_SHOTS && page.screenshot({ path: join(process.env.STAR_SHOTS, name + ".png") });
const samples = resolve(process.env.STAR_PREVIEW_SAMPLES);
const source = (await readdir(samples, { recursive: true })).find((f) => /\.ymt$/i.test(f));
const dir = await mkdtemp(join(tmpdir(), "star-ymt-"));
const [a, b, xml, back] = ["a.ymt", "b.ymt.xml", "a.ymt.xml", "a_binary.ymt"].map((f) => join(dir, f));
await copyFile(join(samples, source), a);

const answers = [];
try {
  await page.waitForSelector(".shell");
  if (await page.locator(".tour").isVisible()) await page.locator(".tour button").first().click();
  await page.setViewportSize({ width: 1280, height: 900 });
  await page.evaluate(([dir]) => window.__TAURI_INTERNALS__.invoke("create_project", { parent: dir, name: "YMT" }), [dir]);
  await page.reload();
  // Only the native file dialogs are replaced; each takes the next queued path.
  await page.exposeFunction("dialogAnswer", () => answers.shift() ?? null);
  await page.evaluate(() => {
    const send = window.fetch;
    window.fetch = async (url, init) => /ipc\.localhost\/plugin.*dialog.*(open|save)/.test(String(url))
      ? new Response(JSON.stringify(await window.dialogAnswer()), { headers: { "Content-Type": "application/json", "Tauri-Response": "ok" } })
      : send(url, init);
  });
  await page.locator(".nav").getByRole("button", { name: /^(Kleidung|Clothing)$/ }).click();
  await page.getByRole("button", { name: /^(YMT vergleichen|Compare YMT)$/ }).click();
  const dialog = page.getByRole("dialog");
  const result = dialog.getByTestId("ymt-result");
  const pick = async (side, path) => {
    answers.push(path);
    await dialog.getByRole("button", { name: new RegExp(`^${side}: `) }).click();
  };
  await pick("A", a);
  await pick("B", a);
  await result.getByText(/^(Inhalt identisch|Same content)$/).waitFor();
  answers.push(xml);
  await dialog.getByRole("button", { name: /^(Als XML|As XML)/ }).first().click();
  await page.waitForFunction(() => /YMT (gespeichert|saved)/.test(document.body.innerText));
  const text = await readFile(xml, "utf8");
  assert.match(text, /<CPedVariationInfo name=/);
  await writeFile(b, text.replace(/<propMask value="\d+" \/>/, '<propMask value="200" />'));
  await pick("B", b);
  await result.getByText(/^(Unterschiede|Differences): 1$/).waitFor();
  assert.match(await result.innerText(), /(Maske|Mask): \d+ → 200/);
  await shot("ymt-compare");
  await pick("A", xml);
  await dialog.getByRole("button", { name: /^(Als binäre|As binary)/ }).nth(1).waitFor();
  answers.push(back);
  await dialog.getByRole("button", { name: /^(Als binäre|As binary)/ }).first().click();
  for (let i = 0; !(await readFile(back).catch(() => null)); i++) {
    assert(i < 50, "binary YMT missing");
    await page.waitForTimeout(100);
  }
  assert.equal((await readFile(back)).subarray(0, 4).toString(), "RSC7");
  console.log("ok");
} finally {
  await browser.close();
}
