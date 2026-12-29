// Run against an isolated WebView2 debug profile.
import { chromium } from "playwright-core";
import assert from "node:assert/strict";

const browser = await chromium.connectOverCDP("http://127.0.0.1:9331");
const page = browser.contexts()[0].pages()[0];
page.setDefaultTimeout(8000);
try {
  await page.waitForSelector(".shell");
  if (await page.locator(".tour").isVisible()) await page.locator(".tour button").first().click();
  await page.emulateMedia({ colorScheme: "dark" });
  await page.setViewportSize({ width: 1060, height: 820 });
  await page.getByRole("button", { name: /^(Einstellungen|Settings)$/ }).click();
  const panel = page.locator(".legacy-settings");
  await panel.getByText(/CodeWalker.Core.dll/).waitFor();
  await panel.screenshot({ path: "../target/GTA-Einstellungen.png" });

  // Exercise wrapping without changing the configured game installation.
  await panel.locator(".card-desc").evaluateAll(rows => {
    for (const row of [rows.at(0), rows.at(-1)]) {
      row.append(" C:/" + "SteamLibrary".repeat(12) + "/Grand Theft Auto V");
      const actions = row.closest(".card").querySelector(".legacy-actions");
      const clear = document.createElement("button");
      clear.textContent = "Entfernen";
      clear.style.width = "105px";
      actions.append(clear);
    }
  });
  for (const width of [1060, 960, 820, 720, 1280]) {
    await page.setViewportSize({ width, height: 820 });
    await panel.scrollIntoViewIfNeeded();
    const issues = await panel.evaluate(section => {
      const bad = [];
      for (const el of section.querySelectorAll(".card, .card-text, .legacy-actions, button")) {
        if (el.scrollWidth > el.clientWidth + 1) bad.push(el.className);
      }
      for (const card of section.querySelectorAll(".card")) {
        const a = card.firstElementChild.getBoundingClientRect();
        const b = card.lastElementChild.getBoundingClientRect();
        if (a.right > b.left && a.bottom > b.top) bad.push("overlap");
      }
      return bad;
    });
    assert.deepEqual(issues, [], String(width));
    console.log("Settings layout passed", width);
  }
} finally {
  await browser.close();
}
