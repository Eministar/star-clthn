import { api } from "../api";

export function decode(base64: string) {
  return Uint8Array.from(atob(base64), (c) => c.charCodeAt(0)).buffer;
}

/** Draws the UV triangles that use `texture`. Returns their number. */
export async function drawUv(canvas: HTMLCanvasElement, fileId: number, variant: number | undefined, texture: string) {
  const { width: w, height: h } = canvas;
  const [info, maps] = await Promise.all([api.clothingModelInfo(fileId), api.clothingModelTextures(fileId, 0, variant)]);
  const lod = info[0]?.lods[0];
  if (!lod) return 0;
  const { meshes } = await api.clothingModelGeometry(fileId, 0, lod);
  const ctx = canvas.getContext("2d")!;
  ctx.clearRect(0, 0, w, h);
  ctx.beginPath();
  let count = 0;
  for (const mesh of meshes) {
    if (!mesh.hasUv || maps.materials[mesh.shader]?.externalDiffuse?.toLowerCase() !== texture.toLowerCase()) continue;
    const vertices = new Float32Array(decode(mesh.vertices)); // 12 floats per vertex, UV0 at 6
    const indices = new Uint32Array(decode(mesh.indices));
    for (let i = 0; i + 2 < indices.length; i += 3) {
      const p = [0, 1, 2].map((k) => { const at = indices[i + k] * 12 + 6; return [vertices[at], vertices[at + 1]]; });
      // The texture repeats, so islands outside 0–1 are shown where they sample.
      const u = Math.floor((p[0][0] + p[1][0] + p[2][0]) / 3), v = Math.floor((p[0][1] + p[1][1] + p[2][1]) / 3);
      ctx.moveTo((p[0][0] - u) * w, (p[0][1] - v) * h);
      ctx.lineTo((p[1][0] - u) * w, (p[1][1] - v) * h);
      ctx.lineTo((p[2][0] - u) * w, (p[2][1] - v) * h);
      ctx.closePath();
      count++;
    }
  }
  ctx.lineWidth = Math.max(1, w / 1024);
  ctx.strokeStyle = "#00e5ff";
  ctx.stroke();
  return count;
}
