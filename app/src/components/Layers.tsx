import { Button, Checkbox, Input, Menu, MenuDivider, MenuItem, MenuList, MenuPopover, MenuTrigger, Select, Slider } from "@fluentui/react-components";
import { ArrowRedo20Regular, ArrowUndo20Regular, ChevronDown16Regular, Copy16Regular, Delete16Regular, Eye16Regular, EyeOff16Regular, Image20Regular, MoreHorizontal20Regular, PaintBrush20Regular, TextT20Regular } from "@fluentui/react-icons";
import { lazy, Suspense, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ask } from "@tauri-apps/plugin-dialog";
import { save } from "../api";
import { api, EncodeOptions, errorMessage, FileRow, StudioTexture, VariantSource } from "../api";
import { useI18n } from "../i18n";
import { useApp } from "../state";
import { isCommandKey } from "../platform";
import { drawUv, loadSurface } from "./uv";
import { axes, Decal, dot, front, locate, place, settle, startWidth, sub, Surface, Vec } from "./decal";
import { compose, image, Layer, Placed, Stroke } from "./layerPaint";
import type { Hit } from "./ModelViewer";

const Model = lazy(() => import("./ModelViewer"));
type Tool = "move" | "brush" | "eraser" | "picker" | "mask" | "restore";
type Props = {
  tex: StudioTexture;
  path: string | null;
  options: EncodeOptions;
  /** The file holds only this texture, so it can become a colour of its own. */
  single: boolean;
  close: () => void;
  applied: () => Promise<void>;
};
async function documentStore(key: string, layers?: Layer[]): Promise<Layer[] | undefined> {
  return new Promise((resolve, reject) => {
    const req = indexedDB.open("star-layer-documents", 1);
    req.onupgradeneeded = () => req.result.createObjectStore("layers");
    req.onerror = () => reject(req.error);
    req.onsuccess = () => {
      const db = req.result;
      const tx = db.transaction("layers", layers ? "readwrite" : "readonly");
      const store = tx.objectStore("layers");
      const r = layers ? store.put(layers, key) : store.get(key);
      tx.oncomplete = () => {
        db.close();
        resolve(layers ?? r.result);
      };
      tx.onabort = () => {
        db.close();
        reject(tx.error);
      };
    };
  });
}
export function Layers({ tex, path, options, single, close, applied }: Props) {
  const app = useApp(),
    { lang } = useI18n(),
    de = lang === "de";
  const { width: w, height: h } = tex;
  const key = JSON.stringify([path, tex.name, w, h, tex.contentHash]);
  const canvas = useRef<HTMLCanvasElement>(null);
  const [base, setBase] = useState<HTMLImageElement>();
  const [layers, set] = useState<Layer[]>([]);
  const [past, history] = useState<Layer[][]>([]),
    [future, redo] = useState<Layer[][]>([]);
  const [selected, select] = useState("");
  const [original, compare] = useState(false);
  const [grid, toggleGrid] = useState(false);
  const [files, models] = useState<FileRow[]>([]);
  /** Part of an addon pack, so the design can be saved as one of its colours. */
  const [addon, setAddon] = useState(false);
  const [uv, toggleUv] = useState(false);
  const uvCanvas = useRef<HTMLCanvasElement>(null);
  const [surface, setSurface] = useState<Surface>();
  const [home, setHome] = useState<Decal>();
  const placed = useRef(new WeakMap<Layer, Placed>());
  const pick = useRef<((x: number, y: number) => Hit | null) | null>(null);
  const [version, show] = useState(0);
  const live = useRef<HTMLCanvasElement>(null!);
  if (!live.current) {
    // 2048 px stay sharp on the model and upload fast enough to follow the mouse.
    const ratio = Math.min(1, 2048 / Math.max(w, h));
    live.current = Object.assign(document.createElement("canvas"), { width: Math.max(1, w * ratio), height: Math.max(1, h * ratio) });
  }
  const [flat, showFlat] = useState(!app.pageParams.design);
  const textInput = useRef<HTMLInputElement>(null);
  const [busy, working] = useState(false);
  const [ready, rendered] = useState(false);
  const [dirty, mark] = useState(false);
  useEffect(() => {
    if (!files.length) return;
    let active = true;
    loadSurface(files[0].id, app.pageParams.returnVariant, tex.name).then((s) => {
      if (!active) return;
      const start = front(s);
      setSurface(s);
      if (start) setHome(place(s, start, w, h, [0, 0, 1]));
    }).catch(report);
    return () => { active = false; };
  }, [files]);
  useEffect(() => {
    if (!uv || !surface) return;
    if (surface.length) drawUv(uvCanvas.current!, surface);
    else {
      toggleUv(false);
      report(Error(de ? "Das Modell nutzt diese Textur nicht." : "The model does not use this texture."));
    }
  }, [uv, surface, flat]);
  const cache = useRef(new Map<string, Promise<HTMLImageElement>>());
  const drag = useRef<{ x: number; y: number; p?: Vec; before: Layer[] } | undefined>(undefined);
  const [tool, choose] = useState<Tool>("move");
  const [width, setWidth] = useState(12);
  const [ink, setInk] = useState("#ffffff");
  const revision = useRef<number | null>(null);
  const readDraft = () => invoke<{document: string|null; revision:number}>("layer_read",{key});
  const saveDraft = async () => {
    const rev = revision.current ?? (await readDraft()).revision;
    if (revision.current === null && rev && !(await ask(de ? "Vorhandenen Entwurf ersetzen?" : "Replace existing draft?"))) return false;
    revision.current = await invoke<number>("layer_save",{ key, revision:rev, document:JSON.stringify(layers) });
    return true;
  };
  const stroke = useRef<{ id:string; field:"mask"|"paint"; done: Stroke[]; path: Stroke; p?: Vec } | undefined>(undefined);
  const current = layers.find((l) => l.id === selected);
  const report = (e: unknown) => app.notify("error", errorMessage(e));
  const run = async (f: () => Promise<void>) => {
    working(true);
    try {
      await f();
    } catch (e) {
      report(e);
    } finally {
      working(false);
    }
  };
  useEffect(() => {
    let active = true;
    api
      .studioPreview(tex.index, 4096)
      .then(image)
      .then((img) => {
        if (active) setBase(img);
      })
      .catch(report);
    if (app.pageParams.returnItem)
      api
        .getItem(app.pageParams.returnItem)
        .then((d) => {
          if (
            active &&
            d.variations.some((v) => v.file.id === app.pageParams.returnVariant && v.file.absPath === path)
          ) {
            models(d.drawables);
            setAddon(!!d.item.collection);
          }
        })
        .catch(report);
    return () => {
      active = false;
    };
  }, []);
  function change(next: Layer[]) {
    history((p) => [...p.slice(-39), layers]);
    redo([]);
    set(next);
    mark(true);
  }
  function patch(delta: Partial<Layer>) {
    if (current && (!current.locked || "locked" in delta || "hidden" in delta))
      change(layers.map((l) => (l === current ? { ...l, ...delta } : l)));
  }
  function add(kind: Layer["kind"], src?: string, spot?: { x: number; y: number; hit?: Hit }) {
    choose(kind === "paint" ? "brush" : "move");
    const id = crypto.randomUUID();
    const decal = kind === "paint" || !surface || !home || (spot && !spot.hit) ? undefined
      : spot?.hit ? place(surface, spot.hit.p, w, h, spot.hit.up, .04, home.k) : home;
    const wide = decal && startWidth(surface!) / decal.k;
    change([
      ...layers,
      {
        id,
        name: (de ? { text: "Text", image: "Bild", paint: "Malebene", rect: "Rechteck", ellipse: "Kreis" } : { text: "Text", image: "Image", paint: "Paint", rect: "Rectangle", ellipse: "Circle" })[kind] + " " + (layers.length + 1),
        kind,
        src,
        text: "TEXT",
        color: "#ffffff",
        x: spot?.x ?? w / 2,
        y: spot?.y ?? h / 2,
        size: kind === "paint" ? w : Math.min(2 * w, Math.max(1, Math.round(wide ? wide * (kind === "text" ? .4 : 1) : w / (kind === "text" ? 12 : 4)))),
        decal,
        angle: 0,
        opacity: 100,
        hidden: false,
        locked: false,
        flip: false,
        blend: "source-over",
        font: "Segoe UI",
        outline: 0,
      },
    ]);
    select(id);
    compare(false);
    if (kind === "text") setTimeout(() => textInput.current?.select());
  }
  useEffect(() => {
    if (!base) return;
    let active = true;
    rendered(false);
    async function draw() {
      const used = new Set(layers.map((l) => l.src).filter(Boolean));
      for (const k of cache.current.keys()) if (!used.has(k)) cache.current.delete(k);
      const imgs = await Promise.all(
        layers.map((l) => {
          if (!l.src) return;
          if (!cache.current.has(l.src)) cache.current.set(l.src, image(l.src));
          return cache.current.get(l.src);
        }),
      );
      if (!active) return;
      compose(canvas.current!.getContext("2d")!, base!, original ? [] : layers, imgs, surface, placed.current);
      const c = live.current;
      c.getContext("2d")!.clearRect(0, 0, c.width, c.height);
      c.getContext("2d")!.drawImage(canvas.current!, 0, 0, c.width, c.height);
      show((v) => v + 1);
      rendered(true);
    }
    void draw().catch(report);
    return () => {
      active = false;
    };
  }, [base, layers, original, surface]);
  async function png(source = canvas.current!) {
    const blob = await new Promise<Blob | null>((resolve) => source.toBlob(resolve));
    if (!blob) throw Error("PNG");
    return Array.from(new Uint8Array(await blob.arrayBuffer()));
  }
  const canStore = single && addon;
  /** Writes the design into the pack: backed up and undoable like every change of colours. */
  const store = (replace: boolean) => run(async () => {
    // An older draft of this texture stays, everything else remains editable.
    if (revision.current !== null || !(await readDraft()).revision) await saveDraft();
    const item = app.pageParams.returnItem as number;
    const info = await api.variantInfo(await api.variantTargetForItem(item));
    if (info.problems.length) throw Error(info.problems.join(" · "));
    const name = (f: string) => f.split(/[\\/]/).pop()!.toLowerCase();
    const own = info.variants.findIndex((v) => name(v.file ?? "") === name(path ?? ""));
    if (replace && own < 0) throw Error(de ? "Diese Farbe wurde inzwischen geändert. Öffne das Teil neu." : "This colour has changed. Open the item again.");
    const design: VariantSource = { type: "file", path: await api.stageDesign(tex.name, await png(), options) };
    const items = info.variants.map((v, i): VariantSource => replace && i === own ? design : { type: "existing", letter: v.letter });
    const labels = info.variants.map((v) => v.label ?? null);
    if (!replace) { items.push(design); labels.push(null); }
    const plan = await api.planVariants({ target: info.target, items });
    if (plan.errors.length) throw Error(plan.errors.join(" · "));
    const id = await api.startVariants(plan, labels);
    for (;;) {
      const job = (await api.listJobs()).find((j) => j.id === id);
      if (job?.status === "completed") break;
      if (!job || job.status === "failed" || job.status === "cancelled") throw Error(job?.error ?? "");
      await new Promise((r) => setTimeout(r, 200));
    }
    // Show the result. The pack is read again right after the change.
    const letter = plan.rows[replace ? own : plan.rows.length - 1].letter.toLowerCase();
    let shown: number | undefined;
    for (let i = 0; i < 25 && !shown; i++) {
      shown = (await api.getItem(item)).variations.find((v) => v.file.textureLetter?.toLowerCase() === letter)?.file.id;
      if (!shown) await new Promise((r) => setTimeout(r, 200));
    }
    app.navigate("clothing", { itemId: item, variantId: shown });
  });
  const discard = () => !dirty || ask(de ? "Ungespeicherte Ebenen verwerfen?" : "Discard unsaved layers?");
  function localPoint(l:Layer,x:number,y:number,p?:Vec):[number,number] {
    const k=w/Math.max(1,l.size), mirror=l.flip?-1:1;
    const on = l.decal && (p ?? locate(surface!, x/w, y/h, l.decal.p));
    if (l.decal && on) {
      const { right, down } = axes(l.decal, l.angle), r = sub(on, l.decal.p);
      return [dot(r,right)/l.decal.k*k*mirror, dot(r,down)/l.decal.k*k];
    }
    const a= -l.angle*Math.PI/180;
    return [((x-l.x)*Math.cos(a)-(y-l.y)*Math.sin(a))*k*mirror,((x-l.x)*Math.sin(a)+(y-l.y)*Math.cos(a))*k];
  }
  /** Both views call these with texture pixels; the model also knows the surface point `hit`. */
  function begin(x: number, y: number, hit?: Hit): boolean {
    if (busy || original || drag.current || !ready) return false;
    if (tool === "picker") {
      const rgb = canvas.current!.getContext("2d")!.getImageData(x, y, 1, 1).data;
      const color = "#" + Array.from(rgb.slice(0, 3)).map((v) => v.toString(16).padStart(2, "0")).join("");
      setInk(color);
      if (current && !current.src && current.kind !== "paint") patch({ color });
      choose(current?.kind === "paint" ? "brush" : "move");
      return true;
    }
    if (tool === "move" && hit) {
      const top = [...layers].reverse().find((l) => {
        const c = placed.current.get(l);
        if (!l.decal || l.hidden || l.locked || !c) return false;
        const { right, down } = axes(l.decal, l.angle), r = sub(hit.p, l.decal.p);
        return Math.abs(dot(r, right)) < c.width / 2 && Math.abs(dot(r, down)) < c.height / 2 && Math.abs(dot(r, l.decal.n)) < Math.max(c.width, c.height) / 2;
      });
      if (!top) return false;
      select(top.id);
      drag.current = { x, y, p: hit.p, before: layers };
      return true;
    }
    if (!current || current.locked || current.hidden) return false;
    if (tool !== "move") {
      const field = tool === "brush" || tool === "eraser" ? "paint" : "mask";
      if (field === "paint" && current.kind !== "paint") return false;
      const path: Stroke = { points: [localPoint(current, x, y, hit?.p)], erase: tool === "eraser" || tool === "mask", width: Math.min(512, Math.max(1, width * w / Math.max(1, current.size))), color: ink };
      stroke.current = { id: current.id, field, done: [], path, p: hit?.p };
      set(layers.map((l) => l === current ? { ...l, [field]: [...(l[field] ?? []), path] } : l));
      mark(true);
    }
    drag.current = { x, y, p: current.decal && (locate(surface!, x / w, y / h, current.decal.p) ?? current.decal.p), before: layers };
    return true;
  }
  function follow(x: number, y: number, hit?: Hit) {
    const d = drag.current;
    if (!d) return;
    const active = stroke.current;
    if (active) {
      const layer = d.before.find((l) => l.id === active.id)!;
      const point = localPoint(layer, x, y, hit?.p), last = active.path.points.at(-1)!;
      if (last[0] === point[0] && last[1] === point[1]) return;
      // Crossing a seam jumps elsewhere in the texture: lift the brush instead of drawing across.
      const jump = !layer.decal && hit && active.p && home && Math.hypot(point[0] - last[0], point[1] - last[1]) * layer.size / w * home.k > 3 * Math.hypot(...sub(hit.p, active.p)) + .01;
      if (jump) active.done.push(active.path);
      active.path = { ...active.path, points: jump ? [point] : [...active.path.points, point] };
      active.p = hit?.p;
      set(d.before.map((l) => l === layer ? { ...l, [active.field]: [...(l[active.field] ?? []), ...active.done, active.path] } : l));
      return;
    }
    const chosen = d.before.find((l) => l.id === selected), to = hit?.p ?? (d.p && locate(surface!, x / w, y / h, chosen?.decal?.p));
    set(d.before.map((l) => {
      if (l.id !== selected && (l.locked || !chosen?.group || l.group !== chosen.group)) return l;
      if (!l.decal) return hit ? l : { ...l, x: l.x + x - d.x, y: l.y + y - d.y };
      if (!to || !d.p) return l;
      const shift = sub(to, d.p), p: Vec = [l.decal.p[0] + shift[0], l.decal.p[1] + shift[1], l.decal.p[2] + shift[2]];
      return { ...l, decal: place(surface!, p, w, h, hit?.up ?? l.decal.up, .04, l.decal.k) };
    }));
    mark(true);
  }
  function release() {
    const d = drag.current;
    if (!d) return;
    history((p) => [...p.slice(-39), d.before]);
    redo([]);
    drag.current = undefined;
    stroke.current = undefined;
  }
  const spot = current && placed.current.get(current);
  const frame = useMemo(() => {
    const d = current?.decal;
    if (!d || !spot || current.hidden || current.locked || original) return null;
    const { right, down } = axes(d, current.angle);
    const corner = (i: number, j: number) => settle(surface!, d, [0, 1, 2].map((e) => d.p[e] + right[e] * i * spot.width / 2 + down[e] * j * spot.height / 2) as Vec);
    return { normal: d.n, corners: [corner(-1, -1), corner(1, -1), corner(1, 1), corner(-1, 1)] };
  }, [current, spot, original]);
  const mine = (hit: Hit) => surface && hit.file === files[0].id && hit.drawable === 0 && hit.texture?.toLowerCase() === tex.name.toLowerCase();
  const texel = (n: number, size: number) => Math.min(size - 1, Math.max(0, (n - Math.floor(n)) * size));
  const loadImage = async (data: string, at?: Parameters<typeof add>[2]) => {
    const img = await image(data);
    if (img.width * img.height > 16777216) throw Error("≤ 16 MP");
    add("image", data, at);
  };
  // An image dragged in from the Explorer lands where it is dropped.
  useEffect(() => {
    const drop = (e: Event) => {
      const { path, x, y } = (e as CustomEvent<{ path: string; x: number; y: number }>).detail;
      e.preventDefault();
      if (busy) return;
      void run(async () => {
        const hit = pick.current?.(x, y), box = canvas.current!.getBoundingClientRect();
        const onTexture = x >= box.left && x < box.right && y >= box.top && y < box.bottom;
        await loadImage(await api.readImage(path), hit && mine(hit) ? { x: texel(hit.u, w), y: texel(hit.v, h), hit }
          : onTexture ? { x: (x - box.left) * w / box.width, y: (y - box.top) * h / box.height } : undefined);
      });
    };
    window.addEventListener("star-drop-image", drop);
    return () => window.removeEventListener("star-drop-image", drop);
  });
  const move = (step: number) => {
    const i = layers.findIndex((l) => l === current),
      j = i + step;
    if (i < 0 || j < 0 || j >= layers.length || layers[j].locked) return;
    const a = [...layers];
    [a[i], a[j]] = [a[j], a[i]];
    change(a);
  };
  const range = (
    field: "size" | "angle" | "opacity" | "outline" | "spacing",
    label: string,
    min: number,
    max: number,
  ) => (
    <label>
      {label} {Math.round(current![field] ?? 0)}
      <Slider
        style={{ width: "100%" }}
        min={min}
        max={max}
        value={current![field] ?? 0}
        disabled={current!.locked}
        onChange={(_, d) => patch({ [field]: d.value })}
      />
    </label>
  );
  const undo = () => {
    if (!past.length || drag.current) return;
    redo([layers, ...future]);
    set(past[past.length - 1]);
    history(past.slice(0, -1));
    mark(true);
  };
  const forward = () => {
    if (!future.length || drag.current) return;
    history([...past, layers]);
    set(future[0]);
    redo(future.slice(1));
    mark(true);
  };
  const flatten = () => current && patch(current.decal
    ? { decal: undefined, ...(spot?.canvas && { x: spot.x + spot.canvas.width / 2, y: spot.y + spot.canvas.height / 2 }) }
    : { decal: place(surface!, locate(surface!, current.x / w, current.y / h) ?? home!.p, w, h, [0, 0, 1], .04, home!.k) });
  const hint = spot && !spot.canvas ? (de ? "Hier ist keine Stoffoberfläche. Zieh das Element auf die Kleidung." : "There is no fabric here. Drag the element onto the clothing.")
    : spot && spot.folded > .05 ? (de ? "Hier ist die Textur gespiegelt: Beide Hälften teilen sich dieselben Pixel. Schieb das Element ganz auf eine Seite." : "The texture is mirrored here: both halves share the same pixels. Move the element fully to one side.")
    : spot && spot.shared > .05 ? (de ? "Diese Stelle der Textur wird mehrfach genutzt. Das Element erscheint auch an einer anderen Stelle, oft auf der Gegenseite." : "This part of the texture is used more than once. The element also appears elsewhere, often on the opposite side.")
    : layers.length ? (de ? "Element ziehen zum Verschieben, Ecken für die Größe, Punkt oben zum Drehen. Daneben ziehen dreht die Ansicht." : "Drag the element to move it, corners to resize, the top dot to rotate. Drag beside it to turn the view.")
    : (de ? "Bild aus dem Explorer auf die Kleidung ziehen oder oben „Text“ wählen." : "Drag an image from Explorer onto the clothing, or choose “Text” above.");
  const views = files.length ? (flat ? 2 : 1) : 1;
  const saveOpen = () => run(async () => {
              if (!(await discard())) return;
              const saved = await readDraft();
              const doc: Layer[] | undefined = saved.document ? JSON.parse(saved.document) : await documentStore(key);
              if (!doc) throw Error(de ? "Keine Ebenen für dieses Original" : "No layers for this original");
              revision.current = saved.revision;
              choose("move");
              compare(false);
              set(doc);
              history([]);
              redo([]);
              select(doc.at(-1)?.id ?? "");
              mark(false);
  });
  const exportPng = () => run(async () => {
              const out = await save({
                defaultPath: "design.png",
                filters: [{ name: "PNG", extensions: ["png"] }],
              });
              if (out && out.toLowerCase().endsWith(".png")) await api.savePreviewPng(out, await png());
  });
  const apply = () => run(async () => {
              if (
                !(await ask(
                  de
                    ? "Mit dem gewählten Kompressionsprofil ins Studio übernehmen? Größe und Qualität können sich ändern."
                    : "Apply using the selected compression profile? Size and quality may change.",
                ))
              )
                return;
              if (!(await saveDraft())) return;
              await invoke("studio_composite", {
                index: tex.index,
                name: tex.name,
                original: tex.contentHash,
                png: await png(),
                options,
              });
              await applied();
  });
  const painting = current?.kind === "paint";
  const tools: [Tool, string][] = painting && tool !== "mask" && tool !== "restore"
    ? [["brush", de ? "Pinsel" : "Brush"], ["eraser", de ? "Radierer" : "Eraser"], ["picker", de ? "Farbe aufnehmen" : "Pick color"]]
    : [["mask", de ? "Maskieren" : "Mask"], ["restore", de ? "Freilegen" : "Reveal"]];
  return (
    <div className="page stack" style={{ height: "100%", overflow: "auto" }} tabIndex={-1} onKeyDown={(e) => {
      if (!isCommandKey(e) || (e.target as HTMLElement).tagName === "INPUT") return;
      const key = e.key.toLowerCase();
      if (key === "z" || key === "y") { e.preventDefault(); if (key === "y" || e.shiftKey) forward(); else undo(); }
    }}>
      <div className="layer-toolbar">
        <Button appearance="subtle" disabled={busy} title={`${tex.name} · ${w} × ${h}`} onClick={async () => { if (await discard()) close(); }}>
          {app.pageParams.design ? (de ? "← Zurück" : "← Back") : "← Studio"}
        </Button>
        <Button appearance="subtle" icon={<ArrowUndo20Regular />} disabled={!past.length || busy} title={de ? "Rückgängig (Strg+Z)" : "Undo (Ctrl+Z)"} aria-label={de ? "Rückgängig" : "Undo"} onClick={undo} />
        <Button appearance="subtle" icon={<ArrowRedo20Regular />} disabled={!future.length || busy} title={de ? "Wiederholen (Strg+Y)" : "Redo (Ctrl+Y)"} aria-label={de ? "Wiederholen" : "Redo"} onClick={forward} />
        <span className="layer-gap" />
        <Button icon={<Image20Regular />} disabled={busy} onClick={() => document.getElementById("star-logo")?.click()}>{de ? "Bild" : "Image"}</Button>
        <Button icon={<TextT20Regular />} disabled={busy} onClick={() => add("text")}>Text</Button>
        <Button icon={<PaintBrush20Regular />} disabled={busy} onClick={() => add("paint")}>{de ? "Malen" : "Paint"}</Button>
        <input
          id="star-logo"
          hidden
          type="file"
          accept="image/png,image/jpeg,image/webp"
          onChange={(e) => {
            const file = e.target.files?.[0];
            e.target.value = "";
            if (!file) return;
            void run(async () => {
              if (file.size > 16777216 || !["image/png", "image/jpeg", "image/webp"].includes(file.type))
                throw Error("PNG, JPG, WEBP ≤ 16 MiB");
              const data = await new Promise<string>((resolve, reject) => {
                const reader = new FileReader();
                reader.onload = () => resolve(String(reader.result));
                reader.onerror = () => reject(reader.error);
                reader.readAsDataURL(file);
              });
              await loadImage(data);
            });
          }}
        />
        <Menu>
          <MenuTrigger disableButtonEnhancement>
            <Button appearance="subtle" icon={<MoreHorizontal20Regular />} disabled={busy}>{de ? "Mehr" : "More"}</Button>
          </MenuTrigger>
          <MenuPopover><MenuList>
            <MenuItem onClick={() => add("rect")}>{de ? "Rechteck einfügen" : "Insert rectangle"}</MenuItem>
            <MenuItem onClick={() => add("ellipse")}>{de ? "Kreis einfügen" : "Insert circle"}</MenuItem>
            <MenuDivider />
            {files.length > 0 && <MenuItem onClick={() => showFlat(!flat)}>{flat ? (de ? "2D-Textur ausblenden" : "Hide 2D texture") : (de ? "2D-Textur zeigen" : "Show 2D texture")}</MenuItem>}
            <MenuItem onClick={() => run(async () => {
              if (!(await saveDraft())) return;
              mark(false);
              app.notify("success", de ? "Entwurf gespeichert" : "Draft saved");
            })}>{de ? "Entwurf speichern" : "Save draft"}</MenuItem>
            <MenuItem onClick={saveOpen}>{de ? "Entwurf öffnen" : "Open draft"}</MenuItem>
            <MenuItem disabled={!ready} onClick={exportPng}>{de ? "Als PNG speichern" : "Save as PNG"}</MenuItem>
            {canStore && <MenuItem disabled={!ready || original || !layers.length} onClick={apply}>{de ? "Ins Studio übernehmen" : "Apply to Studio"}</MenuItem>}
          </MenuList></MenuPopover>
        </Menu>
        <span className="layer-space" />
        {canStore ? <Menu>
          <MenuTrigger disableButtonEnhancement>
            <Button appearance="primary" icon={<ChevronDown16Regular />} iconPosition="after" disabled={!ready || busy || original || !layers.length}>{busy ? (de ? "Speichert …" : "Saving …") : (de ? "Speichern" : "Save")}</Button>
          </MenuTrigger>
          <MenuPopover><MenuList>
            <MenuItem onClick={() => store(false)} subText={de ? "Die bisherigen Farben bleiben, wie sie sind" : "The existing colours stay as they are"}>{de ? "Als neue Farbe" : "As a new colour"}</MenuItem>
            <MenuItem onClick={() => store(true)} subText={de ? "Das Original wird vorher gesichert" : "The original is backed up first"}>{de ? "Diese Farbe ersetzen" : "Replace this colour"}</MenuItem>
          </MenuList></MenuPopover>
        </Menu> : <Button appearance="primary" disabled={!ready || busy || original || !layers.length} onClick={apply}>{de ? "Ins Studio übernehmen" : "Apply to Studio"}</Button>}
      </div>
      {(painting || tool !== "move") && current && !current.locked && !current.hidden && <div className="layer-toolbar">
        {tools.map(([id, label]) => <Button size="small" key={id} appearance={tool === id ? "primary" : "secondary"} disabled={original || busy} onClick={() => choose(id)}>{label}</Button>)}
        {painting && <input type="color" aria-label={de?"Pinselfarbe":"Brush color"} value={ink} onChange={e=>setInk(e.target.value)}/>}
        <Slider size="small" min={1} max={256} aria-label={de?"Pinselgröße":"Brush width"} value={width} onChange={(_,v)=>setWidth(v.value)} /> {width} px
        {!painting && <Button size="small" onClick={() => choose("move")}>{de ? "Fertig" : "Done"}</Button>}
      </div>}
      <div className="layer-editor" data-ready={ready} style={{ "--views": views } as React.CSSProperties}>
        <div className="layer-texture" style={files.length && !flat ? { display: "none" } : undefined}>
          <Checkbox label="Original" checked={original} onChange={() => compare(!original)} />
          <Checkbox label={de ? "Raster" : "Grid"} checked={grid} onChange={() => toggleGrid(!grid)} />
          <Checkbox label="UV" checked={uv} disabled={!files.length} onChange={() => toggleUv(!uv)}
            title={files.length ? undefined : de ? "Textur über ein Kleidungsstück öffnen, damit das Modell bekannt ist" : "Open the texture from a clothing item so its model is known"} />
          {uv && <Button size="small" disabled={busy} onClick={() => run(async () => {
            const out = await save({ defaultPath: "uv.png", filters: [{ name: "PNG", extensions: ["png"] }] });
            if (out?.toLowerCase().endsWith(".png")) await api.savePreviewPng(out, await png(uvCanvas.current!));
          })}>{de ? "UV als PNG" : "UV as PNG"}</Button>}
          <div style={{ position: "relative", width: "100%" }}>
            <canvas
              ref={canvas}
              width={w}
              height={h}
              style={{ width: "100%", touchAction: "none", cursor: tool === "move" ? "move" : "crosshair", background: "#333" }}
              onPointerDown={(e) => {
                if (e.button !== 0) return;
                const rect = e.currentTarget.getBoundingClientRect();
                if (begin((e.clientX - rect.left) * w / rect.width, (e.clientY - rect.top) * h / rect.height) && drag.current)
                  e.currentTarget.setPointerCapture(e.pointerId);
              }}
              onPointerMove={(e) => {
                const rect = e.currentTarget.getBoundingClientRect();
                follow((e.clientX - rect.left) * w / rect.width, (e.clientY - rect.top) * h / rect.height);
              }}
              onLostPointerCapture={release}
            />
            {uv && <canvas ref={uvCanvas} width={w} height={h} data-testid="uv"
              style={{ position: "absolute", inset: 0, width: "100%", pointerEvents: "none" }} />}
            {grid && (
              <div
                style={{
                  position: "absolute",
                  inset: 0,
                  pointerEvents: "none",
                  backgroundImage:
                    "linear-gradient(#9998 1px,transparent 1px),linear-gradient(90deg,#9998 1px,transparent 1px)",
                  backgroundSize: "10% 10%",
                }}
              />
            )}
          </div>
        </div>
        {files.length > 0 && (
          <div className="clothing-preview" style={{ minWidth: 0 }}>
            <Suspense>
              <Model
                files={files}
                name={tex.name}
                variant={app.pageParams.returnVariant}
                thumbnails={null}
                overlay={version ? { name: tex.name, image: live.current, version } : undefined}
                pick={pick}
                edit={surface ? {
                  frame,
                  down: (hit) => {
                    if (!mine(hit)) return false;
                    return begin(texel(hit.u, w), texel(hit.v, h), hit) && !!drag.current;
                  },
                  move: (hit) => { if (mine(hit)) follow(texel(hit.u, w), texel(hit.v, h), hit); },
                  grab: () => { drag.current = { x: 0, y: 0, before: layers }; },
                  transform: (scale, turn) => {
                    const before = drag.current?.before;
                    if (!before) return;
                    set(before.map((l) => l.id === selected ? {
                      ...l, size: Math.round(Math.min(2 * w, Math.max(4, l.size * scale))), angle: Math.round(((l.angle + turn + 540) % 360 + 360) % 360 - 180),
                    } : l));
                    mark(true);
                  },
                  up: release,
                } : undefined}
              />
            </Suspense>
            {surface && !surface.length && <div role="status" className="muted">{de ? "Das Modell nutzt diese Textur nicht. Bearbeite sie in der 2D-Textur." : "The model does not use this texture. Edit it in the 2D texture."}</div>}
            {surface && surface.length > 0 && <div role="status" data-testid="placement">{hint}</div>}
          </div>
        )}
        <div className="stack layer-options">
          {!layers.length && <p className="muted">{de ? "Noch nichts hinzugefügt. Zieh ein Bild auf die Kleidung oder klick oben auf „Text“." : "Nothing added yet. Drag an image onto the clothing or choose “Text” above."}</p>}
          {layers.slice().reverse().map((l) => {
            const label = l.kind === "text" && l.text.trim() ? l.text : l.name;
            return <div key={l.id} className={"layer-row" + (l === current ? " selected" : "")}>
              <button aria-label={l.name} aria-pressed={l === current} onClick={() => { select(l.id); choose(l.kind === "paint" ? "brush" : "move"); }}>{l.group && l.group + " / "}{label}</button>
              <Button size="small" appearance="subtle" icon={l.hidden ? <EyeOff16Regular /> : <Eye16Regular />} aria-label={(l.hidden ? (de ? "Einblenden" : "Show") : (de ? "Ausblenden" : "Hide")) + " " + l.name}
                title={l.hidden ? (de ? "Einblenden" : "Show") : (de ? "Ausblenden" : "Hide")} onClick={() => change(layers.map((x) => x === l ? { ...x, hidden: !x.hidden } : x))} />
              <Button size="small" appearance="subtle" icon={<Delete16Regular />} disabled={l.locked} aria-label={(de ? "Löschen" : "Delete") + " " + l.name}
                title={de ? "Löschen" : "Delete"} onClick={() => { change(layers.filter((x) => x !== l)); choose("move"); }} />
            </div>;
          })}
          {current && (
            <>
              <fieldset disabled={current.locked}>
                {current.kind === "text" && <>
                  <Input input={{ ref: textInput }} aria-label="Text" value={current.text} onChange={(_, d) => patch({ text: d.value })} />
                  <Select aria-label={de ? "Schrift" : "Font"} value={current.font} onChange={(_, d) => patch({ font: d.value })}>
                    {["Segoe UI", "Arial", "Impact", "Georgia", "Consolas"].map((f) => <option key={f}>{f}</option>)}
                  </Select>
                </>}
                {!current.src && !painting && <label className="layer-color">{de ? "Farbe" : "Color"}
                  <input type="color" value={current.color} onChange={(e) => patch({ color: e.target.value })} />
                </label>}
                <Button icon={<Copy16Regular />} onClick={() => {
                  const id = crypto.randomUUID();
                  const { decal: d } = current, side = d && axes(d, 0).right;
                  change([...layers, { ...current, id, x: current.x + 10, decal: d && { ...d, p: d.p.map((v, i) => v + side![i] * .02) as Vec } }]);
                  select(id);
                }}>{de ? "Duplizieren" : "Duplicate"}</Button>
              </fieldset>
              <details>
                <summary>{de ? "Mehr Einstellungen" : "More settings"}</summary>
                <Checkbox label={de ? "Sperren" : "Lock"} checked={current.locked} onChange={() => patch({ locked: !current.locked })} />
                <fieldset disabled={current.locked}>
                  {surface && surface.length > 0 && !painting && <Checkbox checked={!!current.decal} onChange={flatten}
                    label={de ? "Auf dem Modell platzieren" : "Place on the model"} />}
                  {current.kind === "text" && <>
                    <Checkbox label={de?"Fett":"Bold"} checked={current.bold!==false} onChange={()=>patch({bold:current.bold===false})}/>
                    <Checkbox label={de?"Kursiv":"Italic"} checked={!!current.italic} onChange={()=>patch({italic:!current.italic})}/>
                    {range("spacing", de ? "Zeichenabstand" : "Letter spacing", -20, 100)}
                    {range("outline", de ? "Kontur" : "Stroke", 0, 30)}
                    {current.outline > 0 && <label className="layer-color">{de?"Konturfarbe":"Outline color"}<input type="color" value={current.stroke??"#000000"} onChange={e=>patch({stroke:e.target.value})}/></label>}
                  </>}
                  {!painting && <Checkbox label={de?"Schatten":"Shadow"} checked={!!current.shadow} onChange={()=>patch({shadow:!current.shadow})}/>}
                  {range("size", de ? "Größe" : "Size", 1, 2 * w)}
                  {range("angle", de ? "Winkel" : "Angle", -180, 180)}
                  {range("opacity", de ? "Deckkraft" : "Opacity", 0, 100)}
                <Select
                  aria-label={de ? "Mischmodus" : "Blend mode"}
                  value={current.blend}
                  onChange={(_, d) => patch({ blend: d.value as GlobalCompositeOperation })}
                >
                  {["source-over", "multiply", "screen", "overlay", "soft-light", "destination-out"].map(
                    (b, i) => (
                      <option key={b} value={b}>{(de ? ["Normal", "Multiplizieren", "Negativ multiplizieren", "Überlagern", "Weiches Licht", "Ausstanzen"] : ["Normal", "Multiply", "Screen", "Overlay", "Soft light", "Cut out"])[i]}</option>
                    ),
                  )}
                </Select>
                  <Button onClick={() => patch({ flip: !current.flip })}>{de ? "Spiegeln" : "Mirror"}</Button>
                  <div className="layer-toolbar">
                    <Button size="small" onClick={() => move(1)}>{de ? "Nach vorne" : "Forward"}</Button>
                    <Button size="small" onClick={() => move(-1)}>{de ? "Nach hinten" : "Backward"}</Button>
                  </div>
                  <div className="layer-toolbar">
                    <Button size="small" onClick={() => choose("mask")} title={de ? "Teile des Elements mit dem Pinsel verstecken" : "Hide parts of the element with a brush"}>{de ? "Maskieren" : "Mask"}</Button>
                    {!!current.mask?.length && <Button size="small" onClick={()=>patch({mask:[]})}>{de?"Maske löschen":"Clear mask"}</Button>}
                  </div>
                  <Input aria-label="Name" value={current.name} onChange={(_, d) => patch({ name: d.value })} />
                  <Input placeholder={de?"Gruppe (gemeinsam bewegen)":"Group (move together)"} value={current.group??""} maxLength={32} onChange={(_,d)=>patch({group:d.value})}/>
                  {current.group && <Button onClick={()=>change(layers.map(l=>l.group===current.group && !l.locked ? {...l,hidden:!current.hidden}:l))}>
                    {de?"Gruppe ein-/ausblenden":"Toggle group"}
                  </Button>}
                </fieldset>
              </details>
            </>
          )}
        </div>
      </div>
    </div>
  );
}
