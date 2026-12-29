import { bake, Decal, Surface } from "./decal";

export type Stroke = { width:number; color:string; erase:boolean; points:[number,number][] };
export type Layer = {
  paint?: Stroke[];
  mask?: Stroke[];
  group?: string;
  italic?: boolean;
  bold?: boolean;
  stroke?: string;
  shadow?: boolean;
  id: string;
  name: string;
  kind: "text" | "image" | "paint" | "rect" | "ellipse";
  text: string;
  color: string;
  src?: string;
  x: number;
  y: number;
  size: number;
  angle: number;
  opacity: number;
  hidden: boolean;
  locked: boolean;
  flip: boolean;
  blend: GlobalCompositeOperation;
  font: string;
  outline: number;
  spacing?: number;
  /** Placed on the model instead of flat in the texture. */
  decal?: Decal;
};

function trace(ctx: CanvasRenderingContext2D, strokes: Stroke[]) {
  ctx.save();
  ctx.lineCap = ctx.lineJoin = "round";
  for (const stroke of strokes) {
    ctx.globalCompositeOperation = stroke.erase ? "destination-out" : "source-over";
    ctx.lineWidth = stroke.width;
    ctx.strokeStyle = ctx.fillStyle = stroke.color;
    ctx.beginPath();
    const [x,y] = stroke.points[0];
    ctx.moveTo(x,y);
    if (stroke.points.length === 1) {
      ctx.arc(x,y,stroke.width/2,0,Math.PI*2);
      ctx.fill();
    } else {
      for (const [px,py] of stroke.points) ctx.lineTo(px,py);
      ctx.stroke();
    }
  }
  ctx.restore();
}

export async function image(src: string) {
  const img = new Image();
  img.src = src;
  await img.decode();
  return img;
}
/** Draws a layer at its position. The mask uses the size of the canvas. */
function paintLayer(ctx: CanvasRenderingContext2D, l: Layer, img: HTMLImageElement | undefined, w: number, isolated: boolean) {
  ctx.save();
  ctx.translate(l.x, l.y);
  ctx.rotate((l.angle * Math.PI) / 180);
  ctx.scale(l.flip ? -1 : 1, 1);
  if (!isolated) {
    ctx.globalAlpha = l.opacity / 100;
    ctx.globalCompositeOperation = l.blend;
  }
  if (l.shadow && l.kind !== "paint") {
    ctx.shadowColor="#000b";
    ctx.shadowBlur=6;
    ctx.shadowOffsetX=ctx.shadowOffsetY=3;
  }
  ctx.fillStyle = l.color;
  const s = l.size;
  if (l.kind === "paint") {
    ctx.scale(s/w,s/w);
    trace(ctx, l.paint ?? []);
  } else if (img) {
    const height = (s * img.height) / img.width;
    ctx.drawImage(img, -s / 2, -height / 2, s, height);
  } else if (l.kind === "text") {
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    font(ctx, l);
    ctx.strokeStyle=l.stroke ?? "#000000";
    if (l.outline) {
      ctx.lineWidth = l.outline;
      ctx.strokeText(l.text, 0, 0);
    }
    ctx.fillText(l.text, 0, 0);
  } else if (l.kind === "rect") ctx.fillRect(-s / 2, -s / 4, s, s / 2);
  else {
    ctx.beginPath();
    ctx.ellipse(0, 0, s / 2, s / 2, 0, 0, Math.PI * 2);
    ctx.fill();
  }
  if (l.mask?.length) {
    const mask = document.createElement("canvas");
    mask.width=ctx.canvas.width; mask.height=ctx.canvas.height;
    const m=mask.getContext("2d")!;
    m.fillRect(0,0,mask.width,mask.height);
    if (l.kind !== "paint") ctx.scale(s/w,s/w);
    m.setTransform(ctx.getTransform());
    trace(m,l.mask);
    ctx.resetTransform();
    ctx.shadowColor="transparent";
    ctx.globalCompositeOperation="destination-in";
    ctx.drawImage(mask,0,0);
    mask.width=0;
  }
  ctx.restore();
}

export function font(ctx: CanvasRenderingContext2D, l: Layer) {
  ctx.font = (l.italic ? "italic " : "") + (l.bold === false ? "" : "bold ") + l.size + "px " + l.font;
  if ("letterSpacing" in ctx) ctx.letterSpacing = (l.spacing ?? 0) * l.size / 100 + "px";
}

export type Placed = { canvas: HTMLCanvasElement | null; x: number; y: number; width: number; height: number; shared: number; folded: number };
/** The layer on its own, projected onto the surface. */
export function project(l: Layer, img: HTMLImageElement | undefined, s: Surface, w: number, h: number): Placed {
  const c = document.createElement("canvas");
  let ctx = c.getContext("2d", { willReadFrequently: true })!;
  let width = l.size, height = l.kind === "rect" ? l.size / 2 : l.size;
  if (img) height = l.size * img.height / img.width;
  if (l.kind === "text") { font(ctx, l); width = ctx.measureText(l.text).width; height = l.size * 1.3; }
  const pad = 2 * (l.outline + (l.shadow ? 12 : 0) + 2);
  width += pad; height += pad;
  const scale = Math.min(1, 2048 / Math.max(width, height));
  c.width = Math.ceil(width * scale); c.height = Math.ceil(height * scale);
  ctx = c.getContext("2d", { willReadFrequently: true })!;
  ctx.scale(c.width / width, c.height / height);
  paintLayer(ctx, { ...l, x: width / 2, y: height / 2, angle: 0 }, img, w, true);
  const baked = bake(s, { ...l.decal!, k: l.decal!.k / scale }, l.angle, ctx.getImageData(0, 0, c.width, c.height), w, h);
  const size = { width: width * l.decal!.k, height: height * l.decal!.k };
  if (!baked) return { canvas: null, x: 0, y: 0, shared: 0, folded: 0, ...size };
  c.width = baked.width; c.height = baked.height;
  c.getContext("2d")!.putImageData(new ImageData(baked.data as Uint8ClampedArray<ArrayBuffer>, baked.width, baked.height), 0, 0);
  return { canvas: c, x: baked.x, y: baked.y, shared: baked.shared, folded: baked.folded, ...size };
}

/** Draws `base` with all layers on top. `placed` keeps projections, they are the slow part. */
export function compose(output: CanvasRenderingContext2D, base: CanvasImageSource, layers: Layer[], imgs: (HTMLImageElement | undefined)[],
  surface: Surface | undefined, placed: WeakMap<Layer, Placed>) {
  const { width: w, height: h } = output.canvas;
  const scratch = document.createElement("canvas");
  scratch.width = w; scratch.height = h;
  output.clearRect(0, 0, w, h);
  output.drawImage(base, 0, 0, w, h);
  layers.forEach((l, i) => {
    if (l.hidden) return;
    if (l.decal) {
      if (!surface) return;
      const c = placed.get(l) ?? project(l, imgs[i], surface, w, h);
      placed.set(l, c);
      if (!c.canvas) return;
      output.save();
      output.globalAlpha = l.opacity / 100;
      output.globalCompositeOperation = l.blend;
      output.drawImage(c.canvas, c.x, c.y);
      output.restore();
      return;
    }
    const isolated = !!l.mask?.length || l.kind === "paint";
    const ctx = isolated ? scratch.getContext("2d")! : output;
    if (isolated) ctx.clearRect(0,0,w,h);
    paintLayer(ctx, l, imgs[i], w, isolated);
    if (isolated) {
      output.save();
      output.globalAlpha = l.opacity / 100;
      output.globalCompositeOperation = l.blend;
      output.drawImage(scratch,0,0);
      output.restore();
    }
  });
  scratch.width = 0;
}
