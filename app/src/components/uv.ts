import { api } from "../api";
import { Surface, surface } from "./decal";

export function decode(base64: string) {
  return Uint8Array.from(atob(base64), (c) => c.charCodeAt(0)).buffer;
}

/** The part of the model that shows `texture`. */
export async function loadSurface(fileId: number, variant: number | undefined, texture: string): Promise<Surface> {
  const [info, maps] = await Promise.all([api.clothingModelInfo(fileId), api.clothingModelTextures(fileId, 0, variant)]);
  const lod = info[0]?.lods[0];
  if (!lod) return new Float32Array();
  const { meshes } = await api.clothingModelGeometry(fileId, 0, lod);
  return surface(meshes
    .filter((m) => m.hasUv && maps.materials[m.shader]?.externalDiffuse?.toLowerCase() === texture.toLowerCase())
    .map((m) => ({ vertices: new Float32Array(decode(m.vertices)), indices: new Uint32Array(decode(m.indices)) })));
}

export function drawUv(canvas: HTMLCanvasElement, s: Surface) {
  const { width: w, height: h } = canvas;
  const ctx = canvas.getContext("2d")!;
  ctx.clearRect(0, 0, w, h);
  ctx.beginPath();
  for (let t = 0; t < s.length; t += 24) {
    ctx.moveTo(s[t + 6] * w, s[t + 7] * h);
    ctx.lineTo(s[t + 14] * w, s[t + 15] * h);
    ctx.lineTo(s[t + 22] * w, s[t + 23] * h);
    ctx.closePath();
  }
  ctx.lineWidth = Math.max(1, w / 1024);
  ctx.strokeStyle = "#00e5ff";
  ctx.stroke();
}
