// Run from outfit-layers.mjs after adding text and ellipse.
import assert from "node:assert/strict";
export async function testPaint(page) {
  const button = name => page.getByRole("button", { name, exact:true });
  await button(/^(Malen|Paint)$/).click();
  const canvas = page.locator(".page canvas").first();
  const sample = () => canvas.evaluate(c => Array.from(c.getContext("2d").getImageData(Math.floor(.15*c.width), Math.floor(.15*c.height),1,1).data));
  const before = await sample();
  const color = before[0] > 127 ? "#000000" : "#ffffff";
  await page.getByLabel(/^(Brush color|Pinselfarbe)$/).evaluate((el,color) => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,"value").set.call(el,color);
    el.dispatchEvent(new Event("input",{bubbles:true}));
    el.dispatchEvent(new Event("change",{bubbles:true}));
  }, color);
  const draw = async () => {
    const rect = await canvas.boundingBox();
    await page.mouse.move(rect.x+.10*rect.width,rect.y+.15*rect.height);
    await page.mouse.down();
    await page.mouse.move(rect.x+.20*rect.width,rect.y+.15*rect.height,{steps:4});
    await page.mouse.up();
    await page.locator(".layer-editor[data-ready=true]").waitFor();
  };
  await draw();
  const painted=await sample();
  assert.notDeepEqual(painted,before);
  await page.getByText(/^(Mehr Einstellungen|More settings)$/).click();
  await button(/^(Maskieren|Mask)$/).click();
  await draw();
  assert.deepEqual(await sample(),before);
  await button(/^(Rückgängig|Undo)$/).click();
  assert.deepEqual(await sample(),painted);
  await button(/^(Wiederholen|Redo)$/).click();
  assert.deepEqual(await sample(),before);
  await button(/^(Rückgängig|Undo)$/).click();
}
