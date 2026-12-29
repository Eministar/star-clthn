/** Projects artwork onto the clothing surface and bakes it into the texture. Model space is GTA's: Z up, the front faces -Y. */
export type Vec = [number, number, number];
/** Centre, surface normal, up direction and metres per texture pixel. */
export type Decal = { p: Vec; n: Vec; up: Vec; k: number };
/** 24 floats per triangle: three corners of position, normal and UV. UVs are moved into the 0–1 tile. */
export type Surface = Float32Array;
export type Bitmap = { width: number; height: number; data: Uint8ClampedArray };
export type Baked = Bitmap & {
  x: number; y: number;
  /** Share of the artwork that also appears on another part of the model. */
  shared: number;
  /** Share where two sides of the artwork need the same pixels, as on a mirrored centre seam. */
  folded: number;
};

export const dot = (a: Vec, b: Vec) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
export const sub = (a: Vec, b: Vec): Vec => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
const add = (a: Vec, b: Vec, s: number): Vec => [a[0] + b[0] * s, a[1] + b[1] * s, a[2] + b[2] * s];
const cross = (a: Vec, b: Vec): Vec => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const unit = (a: Vec): Vec => { const l = Math.hypot(...a) || 1; return [a[0] / l, a[1] / l, a[2] / l]; };
const STRIDE = 24;
const at = (s: Surface, i: number): Vec => [s[i], s[i + 1], s[i + 2]];

/** `vertices` holds 12 floats each: position, normal, UV, tangent. */
export function surface(meshes: { vertices: Float32Array; indices: Uint32Array }[]): Surface {
  const out = new Float32Array(meshes.reduce((n, m) => n + Math.floor(m.indices.length / 3), 0) * STRIDE);
  let o = 0;
  for (const { vertices: v, indices } of meshes) {
    for (let i = 0; i + 2 < indices.length; i += 3, o += STRIDE) {
      for (let c = 0; c < 3; c++) out.set(v.subarray(indices[i + c] * 12, indices[i + c] * 12 + 8), o + c * 8);
      for (const uv of [6, 7]) {
        const tile = Math.floor((out[o + uv] + out[o + 8 + uv] + out[o + 16 + uv]) / 3);
        for (let c = 0; c < 3; c++) out[o + c * 8 + uv] -= tile;
      }
      if (!out[o + 3] && !out[o + 4] && !out[o + 5]) {
        const face = unit(cross(sub(at(out, o + 8), at(out, o)), sub(at(out, o + 16), at(out, o))));
        for (let c = 0; c < 3; c++) out.set(face, o + c * 8 + 3);
      }
    }
  }
  return out;
}

const normalOf = (s: Surface, t: number): Vec =>
  unit([s[t + 3] + s[t + 11] + s[t + 19], s[t + 4] + s[t + 12] + s[t + 20], s[t + 5] + s[t + 13] + s[t + 21]]);
const centre = (s: Surface, t: number): Vec =>
  [(s[t] + s[t + 8] + s[t + 16]) / 3, (s[t + 1] + s[t + 9] + s[t + 17]) / 3, (s[t + 2] + s[t + 10] + s[t + 18]) / 3];

/** The surface point that shows texture position `u, v`. Several can share it, then the one closest to `near` wins. */
export function locate(s: Surface, u: number, v: number, near?: Vec): Vec | null {
  let best: Vec | null = null, least = Infinity;
  for (let t = 0; t < s.length; t += STRIDE) {
    const ax = s[t + 6], ay = s[t + 7], bx = s[t + 14] - ax, by = s[t + 15] - ay, cx = s[t + 22] - ax, cy = s[t + 23] - ay;
    const area = bx * cy - by * cx;
    if (!area) continue;
    const b = ((u - ax) * cy - (v - ay) * cx) / area, c = (bx * (v - ay) - by * (u - ax)) / area;
    if (b < -1e-4 || c < -1e-4 || b + c > 1.0001) continue;
    const p = add(add(at(s, t), sub(at(s, t + 8), at(s, t)), b), sub(at(s, t + 16), at(s, t)), c);
    const distance = near ? Math.hypot(...sub(p, near)) : 0;
    if (distance < least) { least = distance; best = p; }
  }
  return best;
}

const span = (s: Surface, axis: number) => {
  let low = Infinity, high = -Infinity;
  for (let i = axis; i < s.length; i += 8) { low = Math.min(low, s[i]); high = Math.max(high, s[i]); }
  return [low, high];
};
/** Width of new artwork: a chest print, on small items a quarter of their size. */
export const startWidth = (s: Surface) => Math.min(.12, Math.min(...[0, 2].map((a) => { const [l, h] = span(s, a); return h - l; })) * .25);

/** Chest, thigh or toe: the surface point facing forward, slightly above the middle, with fabric on both sides. */
export function front(s: Surface): Vec | null {
  const [left, right] = span(s, 0), [low, high] = span(s, 2), side = startWidth(s) * .6;
  const x = (left + right) / 2, z = low + (high - low) * .6;
  const spots: { p: Vec; distance: number }[] = [];
  for (let t = 0; t < s.length; t += STRIDE) {
    const p = centre(s, t), facing = -normalOf(s, t)[1];
    if (facing < .3) continue;
    // Squarely forward counts more than central, otherwise trousers start on the inside of a leg.
    spots.push({ p, distance: Math.hypot(p[0] - x, p[2] - z) + p[1] * .25 + (1 - facing) * .5 });
  }
  spots.sort((a, b) => a.distance - b.distance);
  // An opening shows the lining further back, so the depth has to match as well.
  const steps = [0, -1, 1, -.75, .75, -.5, .5, -.25, .25];
  const fabric = (p: Vec) => [0, .5, -.5].every((j) => steps.every((i) => {
    const hit = outermost(s, [0, -1, 0], p[0] + i * side, p[2] + j * side);
    return hit && Math.abs(hit[1] - p[1]) < .035;
  }));
  const tried: Vec[] = [];
  for (const { p } of spots) {
    if (tried.length === 80) break;
    if (tried.some((q) => Math.hypot(p[0] - q[0], p[2] - q[2]) < .015)) continue;
    if (fabric(p)) return p;
    tried.push(p);
  }
  return spots[0]?.p ?? null;
}

/** The outermost fabric seen straight from `n`, at `u` to the right and height `v`. */
function outermost(s: Surface, n: Vec, u: number, v: number): Vec | null {
  const right = cross([0, 0, 1], n);
  let hit: Vec | null = null, depth = -Infinity;
  for (let t = 0; t < s.length; t += STRIDE) {
    if ((s[t + 2] > v && s[t + 10] > v && s[t + 18] > v) || (s[t + 2] < v && s[t + 10] < v && s[t + 18] < v)) continue;
    const p = at(s, t), e = sub(at(s, t + 8), p), f = sub(at(s, t + 16), p);
    const ex = dot(e, right), fx = dot(f, right), dx = u - dot(p, right), dy = v - p[2], area = ex * f[2] - e[2] * fx;
    if (!area) continue;
    const i = (dx * f[2] - dy * fx) / area, j = (ex * dy - e[2] * dx) / area;
    if (i < 0 || j < 0 || i + j > 1 || dot(normalOf(s, t), n) < .2) continue;
    const point = add(add(p, e, i), f, j);
    if (dot(point, n) > depth) { depth = dot(point, n); hit = point; }
  }
  return hit;
}

/** Fabric in a straight view from `n`: x and y run from -1 to 1 across the item. Next to it, the closest fabric. */
export function spot(s: Surface, n: Vec, x: number, y: number): Vec | null {
  const right = cross([0, 0, 1], n), axis = right[0] ? 0 : 1, [a, b] = span(s, axis), [low, high] = span(s, 2);
  const u = (a + b) / 2 * right[axis] + x * (b - a) / 2, v = (low + high) / 2 + y * (high - low) / 2;
  const hit = outermost(s, n, u, v);
  if (hit) return hit;
  let close: Vec | null = null, least = Infinity;
  for (let t = 0; t < s.length; t += STRIDE) {
    if (dot(normalOf(s, t), n) < .2) continue;
    const c = centre(s, t), distance = Math.hypot(dot(c, right) - u, c[2] - v);
    if (distance < least) { least = distance; close = c; }
  }
  return close;
}

/** Moves `point` along the artwork's normal onto the surface, so the frame hugs the clothing. */
export function settle(s: Surface, d: Decal, point: Vec): Vec {
  let least = .05, depth = 0;
  for (let t = 0; t < s.length; t += STRIDE) {
    const r = sub(centre(s, t), point), along = dot(r, d.n), beside = Math.sqrt(Math.max(0, dot(r, r) - along * along));
    if (beside < least && Math.abs(along) < .15 && dot(normalOf(s, t), d.n) > .15) { least = beside; depth = along; }
  }
  return add(point, d.n, depth);
}

/** Orients artwork at `p`. The normal is averaged over `radius`, so folds do not make it wobble. */
export function place(s: Surface, p: Vec, w: number, h: number, hint: Vec, radius = .04, k = 0): Decal {
  let nearest = 0, least = Infinity;
  for (let t = 0; t < s.length; t += STRIDE) {
    const d = Math.hypot(...sub(centre(s, t), p));
    if (d < least) { least = d; nearest = t; }
  }
  const base = normalOf(s, nearest);
  let n: Vec = [0, 0, 0], world = 0, texels = 0;
  for (let t = 0; t < s.length; t += STRIDE) {
    if (t !== nearest && Math.hypot(...sub(centre(s, t), p)) > radius) continue;
    const own = normalOf(s, t);
    if (dot(own, base) < .3) continue;
    const area = Math.hypot(...cross(sub(at(s, t + 8), at(s, t)), sub(at(s, t + 16), at(s, t))));
    n = add(n, own, area + 1e-12);
    world += area;
    texels += Math.abs((s[t + 14] - s[t + 6]) * (s[t + 23] - s[t + 7]) - (s[t + 15] - s[t + 7]) * (s[t + 22] - s[t + 6])) * w * h;
  }
  n = unit(n);
  // Upright on the body; on level surfaces such as a shoe or cap, upright for the person looking at it.
  let up = add([0, 0, 1], n, -n[2]);
  if (Math.hypot(...up) < .35) up = add(hint, n, -dot(hint, n));
  if (Math.hypot(...up) < 1e-3) up = cross(n, [1, 0, 0]);
  return { p, n, up: unit(up), k: k || (texels > 0 && world > 0 ? Math.sqrt(world / texels) : .0005) };
}

/** Right and down in the artwork, after turning it by `angle` degrees. */
export function axes(d: Decal, angle: number): { right: Vec; down: Vec } {
  const right = cross(d.up, d.n), a = angle * Math.PI / 180, down: Vec = [-d.up[0], -d.up[1], -d.up[2]];
  const turn = (x: Vec, y: Vec, s: number): Vec => add([x[0] * Math.cos(a), x[1] * Math.cos(a), x[2] * Math.cos(a)], y, s * Math.sin(a));
  return { right: turn(right, down, 1), down: turn(down, right, -1) };
}

/**
 * Computes the texture pixels covered by `art`, centred on the decal.
 * Every pixel is looked up through its own triangle, so UV seams, rotated and mirrored islands come out right.
 * shortcut: pixels beyond the 0–1 tile are skipped, wrap them if a model with islands across the border turns up.
 */
export function bake(s: Surface, d: Decal, angle: number, art: Bitmap, w: number, h: number): Baked | null {
  const { right, down } = axes(d, angle);
  const depth = Math.max(art.width, art.height) * d.k * .4 + .01;
  const inside = (x: number, y: number) => x >= 0 && y >= 0 && x < art.width && y < art.height;
  const picked: number[][] = [];
  let x0 = w, y0 = h, x1 = 0, y1 = 0;
  for (let t = 0; t < s.length; t += STRIDE) {
    const c: number[] = [];
    let away = 0;
    for (let i = 0; i < 3; i++) {
      const r = sub(at(s, t + i * 8), d.p);
      c.push(s[t + i * 8 + 6] * w, s[t + i * 8 + 7] * h, dot(r, right) / d.k + art.width / 2, dot(r, down) / d.k + art.height / 2);
      away += dot(r, d.n) / 3;
    }
    const box = Math.max(c[2], c[6], c[10]) >= 0 && Math.min(c[2], c[6], c[10]) < art.width
      && Math.max(c[3], c[7], c[11]) >= 0 && Math.min(c[3], c[7], c[11]) < art.height && Math.abs(away) < depth;
    if (!box || dot(normalOf(s, t), d.n) < .15) continue; // the lining or a side turned away
    picked.push(c);
    x0 = Math.min(x0, c[0], c[4], c[8]); x1 = Math.max(x1, c[0], c[4], c[8]);
    y0 = Math.min(y0, c[1], c[5], c[9]); y1 = Math.max(y1, c[1], c[5], c[9]);
  }
  x0 = Math.max(0, Math.floor(x0) - 1); y0 = Math.max(0, Math.floor(y0) - 1);
  x1 = Math.min(w, Math.ceil(x1) + 1); y1 = Math.min(h, Math.ceil(y1) + 1);
  const width = x1 - x0, height = y1 - y0;
  if (!picked.length || width <= 0 || height <= 0) return null;
  const data = new Uint8ClampedArray(width * height * 4);
  // Where each pixel was taken from: 0 = unset, positive = inside a triangle, negative = bleed across an edge.
  const from = new Float32Array(width * height * 2);
  let filled = 0, folded = 0;
  for (const c of picked) {
    const bx = c[4] - c[0], by = c[5] - c[1], cx = c[8] - c[0], cy = c[9] - c[1], area = bx * cy - by * cx;
    if (Math.abs(area) < 1e-6) continue;
    // One extra pixel along every edge keeps filtering and mipmaps from showing the seam.
    const ea = Math.hypot(c[8] - c[4], c[9] - c[5]) / Math.abs(area), eb = Math.hypot(cx, cy) / Math.abs(area), ec = Math.hypot(bx, by) / Math.abs(area);
    const left = Math.max(x0, Math.floor(Math.min(c[0], c[4], c[8])) - 1), end = Math.min(x1, Math.ceil(Math.max(c[0], c[4], c[8])) + 1);
    const top = Math.max(y0, Math.floor(Math.min(c[1], c[5], c[9])) - 1), bottom = Math.min(y1, Math.ceil(Math.max(c[1], c[5], c[9])) + 1);
    for (let y = top; y < bottom; y++) for (let x = left; x < end; x++) {
      const px = x + .5 - c[0], py = y + .5 - c[1];
      const b = (px * cy - py * cx) / area, g = (bx * py - by * px) / area, a = 1 - b - g;
      if (a < -ea || b < -eb || g < -ec) continue;
      const sx = a * c[2] + b * c[6] + g * c[10], sy = a * c[3] + b * c[7] + g * c[11];
      if (!inside(sx, sy)) continue;
      const real = a >= 0 && b >= 0 && g >= 0, i = (y - y0) * width + x - x0, old = from[i * 2];
      if (old > 0) {
        if (real && Math.hypot(old - 1 - sx, from[i * 2 + 1] - sy) > 4) folded++;
        continue;
      }
      if (old < 0 && !real) continue;
      from[i * 2] = real ? sx + 1 : -1;
      from[i * 2 + 1] = sy;
      if (real) filled++;
      sample(art, sx, sy, data, i * 4);
    }
  }
  if (!filled) return null;
  // Other places on the body that show the same pixels. The lining right behind the artwork does not count.
  let twice = 0;
  for (let t = 0; t < s.length; t += STRIDE) {
    const a = [s[t + 6] * w, s[t + 7] * h], b = [s[t + 14] * w, s[t + 15] * h], c = [s[t + 22] * w, s[t + 23] * h];
    if (Math.max(a[0], b[0], c[0]) < x0 || Math.min(a[0], b[0], c[0]) >= x1 || Math.max(a[1], b[1], c[1]) < y0 || Math.min(a[1], b[1], c[1]) >= y1) continue;
    const area = Math.abs((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])) / 2;
    for (const [i, j, k] of [[1 / 3, 1 / 3, 1 / 3], [.6, .2, .2], [.2, .6, .2], [.2, .2, .6]]) {
      const x = Math.floor(a[0] * i + b[0] * j + c[0] * k) - x0, y = Math.floor(a[1] * i + b[1] * j + c[1] * k) - y0;
      if (x < 0 || y < 0 || x >= width || y >= height || from[(y * width + x) * 2] <= 0) continue;
      const q = sub([0, 1, 2].map((e) => s[t + e] * i + s[t + 8 + e] * j + s[t + 16 + e] * k) as Vec, d.p);
      if (Math.abs(dot(q, d.n)) > depth || !inside(dot(q, right) / d.k + art.width / 2, dot(q, down) / d.k + art.height / 2)) twice += area / 4;
    }
  }
  return { x: x0, y: y0, width, height, data, shared: Math.min(1, twice / filled), folded: folded / filled };
}

/** Bilinear, weighted by alpha so transparent pixels do not darken the rim. */
function sample(art: Bitmap, x: number, y: number, out: Uint8ClampedArray, o: number) {
  const fx = x - .5, fy = y - .5, left = Math.floor(fx), top = Math.floor(fy);
  let r = 0, g = 0, b = 0, a = 0;
  for (let j = 0; j < 2; j++) for (let i = 0; i < 2; i++) {
    const px = left + i, py = top + j;
    if (px < 0 || py < 0 || px >= art.width || py >= art.height) continue;
    const at = (py * art.width + px) * 4;
    const weight = (i ? fx - left : 1 - fx + left) * (j ? fy - top : 1 - fy + top) * art.data[at + 3];
    r += art.data[at] * weight; g += art.data[at + 1] * weight; b += art.data[at + 2] * weight; a += weight;
  }
  if (a > 0) { out[o] = r / a; out[o + 1] = g / a; out[o + 2] = b / a; out[o + 3] = a; }
}
