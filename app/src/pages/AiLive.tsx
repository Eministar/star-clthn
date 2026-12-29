import { Spinner } from "@fluentui/react-components";
import { CheckmarkCircle20Filled, Cursor24Filled, DismissCircle20Filled } from "@fluentui/react-icons";
import { lazy, Suspense, useEffect, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { api, defaultEncodeOptions, errorMessage, ItemDetail, LiveElement, LiveRequest, McpAuditEntry } from "../api";
import { axes, Decal, front, place, settle, spot, startWidth, Surface, Vec } from "../components/decal";
import { compose, font, image, Layer, Placed, project } from "../components/layerPaint";
import type { createViewer, ModelEdit } from "../components/ModelViewer";
import { loadSurface } from "../components/uv";
import { itemTitle, useI18n } from "../i18n";
import { useApp } from "../state";

const Model = lazy(() => import("../components/ModelViewer"));
type Viewer = ReturnType<typeof createViewer>;
/** What is on the stage. `canvas` replaces the texture once the assistant designs something. */
type Stage = { detail: ItemDetail; variant?: number; canvas?: HTMLCanvasElement; name?: string; ready: (v: Viewer) => void };
type Design = { key: string; canvas: HTMLCanvasElement; base: HTMLImageElement; surface: Surface; name: string; viewer: Viewer; layers: { from: string; layer: Layer }[]; placed: WeakMap<Layer, Placed> };

/** Model space, straight onto each side. */
const SIDES: Record<string, Vec> = { front: [0, -1, 0], back: [0, 1, 0], left: [-1, 0, 0], right: [1, 0, 0] };
// Timers instead of animation frames: those stop while the window is covered, and the assistant waits.
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
const still = () => window.matchMedia("(prefers-reduced-motion: reduce)").matches || document.hidden;

function layerOf(e: LiveElement, s: Surface, w: number, h: number, src?: string): Layer | null {
  const start = front(s), side = e.view ?? "front";
  const middle = e.x === undefined && e.y === undefined && side === "front";
  const p = middle ? start : spot(s, SIDES[side], (e.x ?? 0) / 100, (e.y ?? 0) / 100);
  if (!p) return null;
  // One scale for the whole item, so a millimetre is the same everywhere.
  const decal = place(s, p, w, h, [0, 0, 1], .04, start ? place(s, start, w, h, [0, 0, 1]).k : 0);
  const layer: Layer = {
    id: crypto.randomUUID(), name: e.text ?? e.kind, kind: e.kind, src, text: e.text ?? "", color: e.color ?? "#ffffff", x: 0, y: 0, size: 100,
    decal, angle: e.angle ?? 0, opacity: e.opacity ?? 100, hidden: false, locked: false, flip: false, blend: "source-over", font: e.font ?? "Segoe UI", outline: 0,
  };
  const width = (e.width ? e.width / 1000 : startWidth(s)) / decal.k;
  if (e.kind === "text") {
    const ctx = document.createElement("canvas").getContext("2d")!;
    font(ctx, layer);
    layer.size = e.width ? 100 * width / Math.max(1, ctx.measureText(layer.text).width) : width * .4;
  } else layer.size = width;
  return { ...layer, size: Math.max(1, layer.size) };
}

function outline(s: Surface, l: Layer, placed: Placed): ModelEdit["frame"] {
  const d = l.decal as Decal, { right, down } = axes(d, l.angle);
  return { normal: d.n, corners: [[-1, -1], [1, -1], [1, 1], [-1, 1]].map(([i, j]) =>
    settle(s, d, [0, 1, 2].map((e) => d.p[e] + right[e] * i * placed.width / 2 + down[e] * j * placed.height / 2) as Vec)) };
}

export function AiLive() {
  const app = useApp(), { t, lang } = useI18n(), de = lang === "de";
  const [steps, setSteps] = useState<McpAuditEntry[]>([]);
  const [stage, setStage] = useState<Stage>();
  const [frame, setFrame] = useState<ModelEdit["frame"]>(null);
  const [version, show] = useState(0);
  const [problem, setProblem] = useState("");
  const design = useRef<Design | null>(null);
  const opened = useRef<string | null>(null);
  const area = useRef<HTMLDivElement>(null), ghost = useRef<HTMLDivElement>(null);

  async function use(path: string) {
    if (opened.current === path) return;
    const info = await api.openProject(path);
    opened.current = path;
    flushSync(() => app.setProject(info));
  }

  async function begin(r: LiveRequest): Promise<Design> {
    const key = JSON.stringify([r.project, r.itemId, r.variantId]);
    await use(r.project);
    const [detail, info] = await Promise.all([api.getItem(r.itemId), api.studioOpen(r.file)]);
    if (info.textures.length !== 1) throw Error(de ? "Diese YTD enthält mehrere Texturen und kann hier nicht gestaltet werden." : "This YTD holds several textures and cannot be designed here.");
    const tex = info.textures[0];
    if (design.current?.key === key) return design.current;
    const [base, surface] = await Promise.all([api.studioPreview(tex.index, 4096).then(image), loadSurface(r.modelId, r.variantId, tex.name)]);
    if (!surface.length) throw Error(de ? "Das Modell nutzt diese Textur nicht." : "The model does not use this texture.");
    const canvas = Object.assign(document.createElement("canvas"), { width: tex.width, height: tex.height });
    compose(canvas.getContext("2d")!, base, [], [], surface, new WeakMap());
    const viewer = await new Promise<Viewer>((ready, fail) => {
      setTimeout(() => fail(Error(de ? "Das 3D-Modell konnte nicht geladen werden." : "The 3D model could not be loaded.")), 25000);
      setStage({ detail, variant: r.variantId, canvas, name: tex.name, ready });
    });
    return design.current = { key, canvas, base, surface, name: tex.name, viewer, layers: [], placed: new WeakMap() };
  }

  /** Carries the picture from the steps to its place, like a hand would. */
  async function carry(d: Design, l: Layer, img?: HTMLImageElement) {
    const at = d.viewer.project([l.decal!.p], l.decal!.n), g = ghost.current, box = area.current?.getBoundingClientRect();
    if (!at || !g || !box || still()) return;
    const c = d.viewer.canvas.getBoundingClientRect();
    const paper = document.createElement("canvas");
    paper.width = 130;
    paper.height = img ? Math.max(1, Math.round(130 * img.height / img.width)) : 65;
    const ctx = paper.getContext("2d")!;
    if (img) ctx.drawImage(img, 0, 0, paper.width, paper.height);
    else {
      ctx.fillStyle = l.color;
      if (l.kind === "text") { font(ctx, { ...l, size: 32 }); ctx.textAlign = "center"; ctx.textBaseline = "middle"; ctx.fillText(l.text, 65, 32, 126); }
      else if (l.kind === "rect") ctx.fillRect(0, 0, 130, 65);
      else { ctx.arc(65, 32, 32, 0, Math.PI * 2); ctx.fill(); }
    }
    g.prepend(paper);
    const from = [box.width - 90, 60], to = [c.left - box.left + at[0][0], c.top - box.top + at[0][1]];
    g.style.display = "block";
    const begin = performance.now();
    for (let k = 0; k < 1; await wait(12)) {
      k = Math.min(1, (performance.now() - begin) / 800);
      const e = 1 - (1 - k) ** 3;
      g.style.transform = `translate(${from[0] + (to[0] - from[0]) * e}px, ${from[1] + (to[1] - from[1]) * e}px) translate(-50%, -50%)`;
    }
    g.style.display = "none";
    paper.remove();
  }

  async function create(r: LiveRequest) {
    const d = await begin(r), { width: w, height: h } = d.canvas, notes: string[] = [];
    const wanted = r.elements.map((e) => JSON.stringify(e));
    // What is already on the model stays there, everything from the first difference on is placed anew.
    let same = 0;
    while (same < wanted.length && d.layers[same]?.from === wanted[same]) same++;
    d.layers.length = same;
    const pictures = new Map<string, HTMLImageElement>();
    const draw = (list: Layer[]) => {
      compose(d.canvas.getContext("2d")!, d.base, list, list.map((l) => l.src ? pictures.get(l.src) : undefined), d.surface, d.placed);
      flushSync(() => show((v) => v + 1));
    };
    for (const { layer } of d.layers) if (layer.src) pictures.set(layer.src, await image(layer.src));
    draw(d.layers.map((l) => l.layer));
    for (let i = same; i < wanted.length; i++) {
      const e = r.elements[i], src = e.path && await api.readImage(e.path);
      const img = src ? await image(src) : undefined;
      if (img) pictures.set(src!, img);
      const layer = layerOf(e, d.surface, w, h, src || undefined);
      if (!layer) throw Error(`${de ? "Kein Stoff an dieser Stelle" : "No fabric at this position"}: ${i + 1}`);
      const before = d.layers.map((l) => l.layer);
      d.viewer.setView(e.view ?? "front", 0, true);
      await carry(d, layer, img);
      const drop = performance.now();
      for (let k = still() ? 1 : 0; k < 1; await wait(12)) {
        k = Math.min(1, (performance.now() - drop) / 350);
        draw([...before, { ...layer, id: "drop", size: layer.size * (1.35 - .35 * k), opacity: layer.opacity * (.4 + .6 * k) }]);
      }
      d.layers.push({ from: wanted[i], layer });
      draw([...before, layer]);
      const placed = d.placed.get(layer) ?? project(layer, img, d.surface, w, h);
      if (!placed.canvas) notes.push(`Element ${i + 1}: ${de ? "nicht sichtbar" : "not visible"}`);
      if (placed.shared > .05) notes.push(`Element ${i + 1}: ${de ? "erscheint auch an einer zweiten Stelle, weil das Modell diese Texturfläche doppelt nutzt" : "also appears in a second place, because the model uses this part of the texture twice"}`);
      if (placed.folded > .05) notes.push(`Element ${i + 1}: ${de ? "wird an der Mittelnaht gespiegelt" : "is mirrored at the centre seam"}`);
      setFrame(outline(d.surface, layer, placed));
      if (!still()) await wait(500);
    }
    flushSync(() => setFrame(null));
    const images = [];
    for (const view of new Set(r.elements.map((e) => e.view ?? "front"))) {
      d.viewer.setView(view, 0, true);
      const shot = d.viewer.snapshot(), small = document.createElement("canvas"), scale = Math.min(1, 900 / Math.max(shot.width, shot.height));
      small.width = shot.width * scale; small.height = shot.height * scale;
      small.getContext("2d")!.drawImage(shot, 0, 0, small.width, small.height);
      images.push({ view, png: small.toDataURL("image/png").split(",")[1] });
    }
    const blob = await new Promise<Blob | null>((done) => d.canvas.toBlob(done));
    if (!blob) throw Error("PNG");
    const stagedFile = await api.stageDesign(d.name, Array.from(new Uint8Array(await blob.arrayBuffer())), defaultEncodeOptions);
    return { stagedFile, notes, images };
  }

  const latest = useRef({ create, use });
  latest.current = { create, use };
  useEffect(() => {
    let active = true, seen = 0, shown = "";
    const since = new Date(Date.now() - 60000).toISOString();
    void (async () => {
      while (active) {
        try {
          const { size, steps: log, request } = await api.mcpLive(seen);
          seen = size;
          if (log) setSteps(log.filter((e) => e.ts > since));
          if (request) {
            setProblem("");
            const answer = await latest.current.create(request).catch((e) => ({ error: errorMessage(e) }));
            if ("error" in answer) { setFrame(null); setProblem(answer.error); }
            await api.mcpLiveAnswer(request.id, answer);
          } else if (log) {
            // Other steps: show the piece of clothing they are about.
            const step = log.find((e) => e.event === "tool_start" && e.ts > since && e.project && (e.args as { itemId?: number })?.itemId);
            const item = (step?.args as { itemId?: number })?.itemId, key = `${step?.project}/${item}`;
            if (step && key !== shown && step.tool !== "design_clothing" && JSON.parse(design.current?.key ?? "[]")[1] !== item) {
              shown = key;
              await latest.current.use(step.project!);
              const detail = await api.getItem(item!);
              design.current = null;
              setStage(detail.drawables.length ? { detail, variant: detail.variations[0]?.file.id, ready: () => {} } : undefined);
            }
          }
        } catch (e) { setProblem(errorMessage(e)); }
        await wait(250);
      }
    })();
    return () => { active = false; };
  }, []);

  const ended = new Map(steps.filter((e) => e.event === "tool_call").map((e) => [e.call, e]));
  const calls = steps.filter((e) => e.event === "tool_start");
  const about = (e: McpAuditEntry) => {
    const a = (e.args ?? {}) as Record<string, unknown>;
    if (Array.isArray(a.elements)) return (a.elements as LiveElement[]).map((x) => x.text ?? x.path?.split(/[\\/]/).pop() ?? x.kind).join(", ");
    return Object.values(a).filter((v): v is string => typeof v === "string" && v !== "***" && !v.startsWith("plan_")).map((v) => v.split(/[\\/]/).pop()).join(" · ");
  };
  return <main className="ai-live" ref={area}>
    <section>
      {stage ? <>
        <h1>{itemTitle(t, stage.detail.item)}</h1>
        <Suspense fallback={<Spinner />}>
          <Model key={`${opened.current}/${stage.detail.item.id}/${stage.variant}/${!!stage.canvas}`} files={stage.detail.drawables} variant={stage.variant} name={itemTitle(t, stage.detail.item)} thumbnails={null}
            overlay={stage.canvas && { name: stage.name!, image: stage.canvas, version }} onReady={stage.ready}
            edit={{ frame, down: () => false, move() {}, grab() {}, transform() {}, up() {} }} />
        </Suspense>
      </> : <div className="empty">{de ? "Sobald die KI an einem Kleidungsstück arbeitet, siehst du es hier in 3D." : "As soon as the assistant works on a piece of clothing, you see it here in 3D."}</div>}
    </section>
    <aside>
      <h2>{calls[0]?.client || (de ? "KI" : "Assistant")}</h2>
      {problem && <p role="alert">{problem}</p>}
      <ol aria-live="polite">
        {calls.map((e) => {
          const end = ended.get(e.call), text = about(e);
          return <li key={e.call} data-state={!end ? "running" : end.ok ? "done" : "failed"}>
            {!end ? <Spinner size="tiny" /> : end.ok ? <CheckmarkCircle20Filled /> : <DismissCircle20Filled />}
            <div>
              <strong>{de ? e.title : e.tool!.replaceAll("_", " ")}</strong>
              {text && <span className="muted">{text}</span>}
              {end?.error && <span className="ai-error">{end.error}</span>}
            </div>
            <time className="muted">{new Date(e.ts).toLocaleTimeString(lang, { hour: "2-digit", minute: "2-digit", second: "2-digit" })}</time>
          </li>;
        })}
      </ol>
      {!calls.length && <p className="muted">{de ? "Warte auf den ersten Schritt …" : "Waiting for the first step …"}</p>}
    </aside>
    <div className="ai-ghost" ref={ghost} aria-hidden><Cursor24Filled /></div>
  </main>;
}
