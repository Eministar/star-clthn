// Projection of logos onto the model. Pure maths, needs no app: node tests/decal.mjs
import assert from "node:assert/strict";
import { axes, bake, front, locate, place, settle, spot, surface } from "../src/components/decal.ts";

// Upright quad facing the viewer (-Y). `uv` maps x and height 0–1 to the texture.
const quad = (x0, x1, uv, y = 0, n = -1) => {
  const corners = [[x0, 0], [x1, 0], [x1, 1], [x0, 1]];
  return {
    vertices: new Float32Array(corners.flatMap(([x, z]) => [x, y, z, 0, n, 0, ...uv(x, z), 0, 0, 0, 0])),
    indices: new Uint32Array([0, 1, 2, 0, 2, 3]),
  };
};
// Left half red, right half blue, top row green.
const art = { width: 40, height: 40, data: new Uint8ClampedArray(6400) };
for (let y = 0; y < 40; y++) for (let x = 0; x < 40; x++) art.data.set(y < 10 ? [0, 255, 0, 255] : x < 20 ? [255, 0, 0, 255] : [0, 0, 255, 255], (y * 40 + x) * 4);
const decal = (s, p) => place(s, p, 100, 100, [0, 0, 1]);
const color = (b, x, y) => { const i = ((y - b.y) * b.width + x - b.x) * 4; return b.data[i + 3] ? [..."rgb"][[0, 1, 2].findIndex((c) => b.data[i + c] > 200)] : "-"; };

// Plain sheet: upright, not mirrored, original size.
const flat = surface([quad(0, 1, (x, z) => [x, 1 - z])]);
let d = decal(flat, [.5, 0, .5]);
assert.deepEqual(d.n.map(Math.round), [0, -1, 0]);
assert(Math.abs(d.k - .01) < 1e-4);
let b = bake(flat, d, 0, art, 100, 100);
assert.equal([color(b, 40, 55), color(b, 60, 55), color(b, 50, 33), color(b, 20, 50)].join(""), "rbg-");
assert.equal(b.shared + b.folded, 0);
b = bake(flat, d, 90, art, 100, 100); // clockwise: the top points right
assert.equal(color(b, 67, 50), "g");
assert(Math.abs(axes(d, 90).right[2] + 1) < 1e-6);

// The sheet lies rotated and mirrored in the texture and must still read upright on the model.
const turned = surface([quad(0, 1, (x, z) => [z, x])]);
b = bake(turned, decal(turned, [.5, 0, .5]), 0, art, 100, 100);
assert.equal([color(b, 45, 40), color(b, 45, 60), color(b, 67, 50)].join(""), "rbg");

// A seam through the middle: both halves land on their own island.
const split = surface([quad(0, .5, (x, z) => [x * .8, 1 - z]), quad(.5, 1, (x, z) => [.55 + (x - .5) * .8, 1 - z])]);
b = bake(split, decal(split, [.5, 0, .5]), 0, art, 100, 100);
assert.equal([color(b, 35, 55), color(b, 60, 55), color(b, 47, 55)].join(""), "rb-");
assert.equal(b.folded, 0);

// Both halves share the same pixels. Dense, because sharing is sampled per triangle.
const strips = (uv) => Array.from({ length: 50 }, (_, i) => quad(i / 50, (i + 1) / 50, uv));
const seam = surface(strips((x, z) => [x % .5, 1 - z]).filter((_, i) => i !== 24 && i !== 49)); // the strips that wrap around
b = bake(seam, decal(seam, [.25, 0, .5]), 0, art, 100, 100);
assert(b.shared > .3 && b.folded === 0, `repeated pixels are reported: ${b.shared}`);
const mirrored = surface([quad(0, .5, (x, z) => [x, 1 - z]), quad(.5, 1, (x, z) => [1 - x, 1 - z])]);
b = bake(mirrored, decal(mirrored, [.5, 0, .5]), 0, art, 100, 100);
assert(b.folded > .5, "a mirrored centre is reported");
b = bake(mirrored, decal(mirrored, [.25, 0, .5]), 0, art, 100, 100);
assert(b.shared > .8 && b.folded === 0, "the other half shows the logo too");

// The lining behind the surface is neither painted nor reported.
const lined = surface([quad(0, 1, (x, z) => [x, 1 - z]), quad(0, 1, (x, z) => [x, 1 - z], .005, 1)]);
b = bake(lined, decal(lined, [.5, 0, .5]), 0, art, 100, 100);
assert.equal(b.shared + b.folded, 0);

// Texture position and surface point belong together, and new artwork starts at the front.
const p = locate(flat, .25, .25);
assert(Math.abs(p[0] - .25) < 1e-5 && Math.abs(p[2] - .75) < 1e-5);
assert.equal(locate(split, .47, .5), null);
assert(locate(mirrored, .25, .5, [1, 0, .5])[0] > .5);
assert(Math.abs(front(flat)[1]) < 1e-6);

// An open jacket: the start point has fabric on both sides instead of sitting at the gap.
const strip = (x0, x1) => Array.from({ length: 200 }, (_, i) => {
  const q = quad(x0 + (i % 10) * (x1 - x0) / 10, x0 + (i % 10 + 1) * (x1 - x0) / 10, (x, z) => [x, 1 - z]);
  for (let c = 0; c < 4; c++) q.vertices[c * 12 + 2] = (Math.floor(i / 10) + q.vertices[c * 12 + 2]) / 20;
  return q;
});
const [chest] = front(surface([...strip(0, .4), ...strip(.5, .9)]));
assert(Math.abs(chest - .45) > .1, `away from the gap: ${chest}`);
// The frame follows the surface behind or in front of the artwork's plane.
assert(Math.abs(settle(flat, { ...decal(flat, [.5, 0, .5]), p: [.5, .02, .5] }, [1 / 3, .02, 2 / 3])[1]) < 1e-5);

// A position in a view: outermost of two layers, right is right for the person looking, gaps take the closest fabric.
const box = surface([quad(0, 1, (x, z) => [x, 1 - z]), ...[quad(0, 1, (x, z) => [x, 1 - z])].map((q) => {
  for (let c = 0; c < 4; c++) q.vertices[c * 12 + 1] -= .1;
  return q;
})]);
const seen = spot(box, [0, -1, 0], .5, -.5);
assert(Math.hypot(seen[0] - .75, seen[1] + .1, seen[2] - .25) < 1e-5, `outer layer: ${seen}`);
assert.equal(spot(box, [0, 1, 0], 0, 0), null, "nothing faces backwards");

// Speed: a dense model and a large logo have to follow the mouse.
const cells = 100, dense = surface(Array.from({ length: cells }, (_, i) => quad(i / cells, (i + 1) / cells, (x, z) => [x, 1 - z])).flatMap((q) => Array(100).fill(q)));
const big = { width: 512, height: 512, data: new Uint8ClampedArray(512 * 512 * 4).fill(255) };
const sheet = surface([quad(0, 1, (x, z) => [x, 1 - z])]);
const start = performance.now();
bake(sheet, place(sheet, [.5, 0, .5], 2048, 2048, [0, 0, 1]), 0, big, 2048, 2048);
place(dense, [.5, 0, .5], 2048, 2048, [0, 0, 1]);
console.log(`Decal checks passed, 512 px on 2048 px and 20,000 triangles in ${Math.round(performance.now() - start)} ms`);
