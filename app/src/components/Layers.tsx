import { Button, Checkbox, Input, Select, Slider } from "@fluentui/react-components";
import { lazy, Suspense, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ask } from "@tauri-apps/plugin-dialog";
import { save } from "../api";
import { api, EncodeOptions, errorMessage, FileRow, StudioTexture } from "../api";
import { useI18n } from "../i18n";
import { useApp } from "../state";
import { drawUv } from "./uv";

const Model = lazy(() => import("./ModelViewer"));
type Stroke = { width:number; color:string; erase:boolean; points:[number,number][] };
type Tool = "move" | "brush" | "eraser" | "picker" | "mask" | "restore";
type Layer = {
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
};
type Props = {
  tex: StudioTexture;
  path: string | null;
  options: EncodeOptions;
  close: () => void;
  applied: () => Promise<void>;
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

async function image(src: string) {
  const img = new Image();
  img.src = src;
  await img.decode();
  return img;
}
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
export function Layers({ tex, path, options, close, applied }: Props) {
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
  const [uv, toggleUv] = useState(false);
  const uvCanvas = useRef<HTMLCanvasElement>(null);
  const [live, preview] = useState("");
  const [busy, working] = useState(false);
  const [ready, rendered] = useState(false);
  const [dirty, mark] = useState(false);
  useEffect(() => {
    if (uv && files.length) void run(async () => {
      if (!(await drawUv(uvCanvas.current!, files[0].id, app.pageParams.returnVariant, tex.name))) {
        toggleUv(false);
        throw Error(de ? "Das Modell nutzt diese Textur nicht." : "The model does not use this texture.");
      }
    });
  }, [uv, files]);
  const cache = useRef(new Map<string, Promise<HTMLImageElement>>());
  const drag = useRef<{ x: number; y: number; before: Layer[] } | undefined>(undefined);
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
  const stroke = useRef<{ id:string; field:"mask"|"paint"; path: Stroke } | undefined>(undefined);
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
          )
            models(d.drawables);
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
  function add(kind: Layer["kind"], src?: string) {
    choose(kind === "paint" ? "brush" : "move");
    const id = crypto.randomUUID();
    change([
      ...layers,
      {
        id,
        name: kind + " " + (layers.length + 1),
        kind,
        src,
        text: "STAR",
        color: "#ffffff",
        x: w / 2,
        y: h / 2,
        size: kind === "paint" ? w : Math.max(1, Math.round(w / (kind === "text" ? 12 : 4))),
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
      const output = canvas.current!.getContext("2d")!;
      const scratch = document.createElement("canvas");
      scratch.width=w; scratch.height=h;
      const ctx = output;
      ctx.clearRect(0, 0, w, h);
      ctx.drawImage(base!, 0, 0);
      if (!original)
        layers.forEach((l, i) => {
          if (l.hidden) return;
          const isolated = !!l.mask?.length || l.kind === "paint";
          const ctx = isolated ? scratch.getContext("2d")! : output;
          if (isolated) ctx.clearRect(0,0,w,h);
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
          const s = l.size,
            img = imgs[i];
          if (l.kind === "paint") {
            ctx.scale(s/w,s/w);
            trace(ctx, l.paint ?? []);
          } else if (img) {
            const height = (s * img.height) / img.width;
            ctx.drawImage(img, -s / 2, -height / 2, s, height);
          } else if (l.kind === "text") {
            ctx.textAlign = "center";
            ctx.textBaseline = "middle";
            ctx.font = (l.italic ? "italic " : "") + (l.bold === false ? "" : "bold ") + s + "px " + l.font;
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
            mask.width=w; mask.height=h;
            const m=mask.getContext("2d")!;
            m.fillRect(0,0,w,h);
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
          if (isolated) {
            output.save();
            output.globalAlpha = l.opacity / 100;
            output.globalCompositeOperation = l.blend;
            output.drawImage(scratch,0,0);
            output.restore();
          }
        });
      scratch.width=0;
      rendered(true);
    }
    void draw().catch(report);
    return () => {
      active = false;
    };
  }, [base, layers, original]);
  useEffect(() => {
    if (!ready || !files.length) return;
    const timer = setTimeout(() => {
      const c = document.createElement("canvas"),
        ratio = Math.min(1, 1024 / Math.max(w, h));
      c.width = Math.max(1, w * ratio);
      c.height = Math.max(1, h * ratio);
      c.getContext("2d")!.drawImage(canvas.current!, 0, 0, c.width, c.height);
      preview(c.toDataURL());
    }, 110);
    return () => clearTimeout(timer);
  }, [ready, layers, files, original]);
  async function png(source = canvas.current!) {
    const blob = await new Promise<Blob | null>((resolve) => source.toBlob(resolve));
    if (!blob) throw Error("PNG");
    return Array.from(new Uint8Array(await blob.arrayBuffer()));
  }
  const discard = () => !dirty || ask(de ? "Ungespeicherte Ebenen verwerfen?" : "Discard unsaved layers?");
  function localPoint(l:Layer,x:number,y:number):[number,number] {
    const a= -l.angle*Math.PI/180, k=w/Math.max(1,l.size);
    return [((x-l.x)*Math.cos(a)-(y-l.y)*Math.sin(a))*k*(l.flip?-1:1),((x-l.x)*Math.sin(a)+(y-l.y)*Math.cos(a))*k];
  }
  const move = (step: number) => {
    const i = layers.findIndex((l) => l === current),
      j = i + step;
    if (i < 0 || j < 0 || j >= layers.length || layers[j].locked) return;
    const a = [...layers];
    [a[i], a[j]] = [a[j], a[i]];
    change(a);
  };
  const range = (
    field: "size" | "angle" | "opacity" | "outline",
    label: string,
    min: number,
    max: number,
  ) => (
    <label>
      {label} {current![field]}
      <Slider
        style={{ width: "100%" }}
        min={min}
        max={max}
        value={current![field]}
        disabled={current!.locked}
        onChange={(_, d) => patch({ [field]: d.value })}
      />
    </label>
  );
  return (
    <div className="page stack" style={{ height: "100%", overflow: "auto" }}>
      <h2>
        {tex.name} · {w} × {h}
        {dirty ? " *" : ""}
      </h2>
      <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
        <Button
          disabled={busy}
          onClick={async () => {
            if (await discard()) close();
          }}
        >
          ← Studio
        </Button>
        <Button
          disabled={!past.length}
          onClick={() => {
            redo([layers, ...future]);
            set(past[past.length - 1]);
            history(past.slice(0, -1));
            mark(true);
          }}
        >
          ↶
        </Button>
        <Button
          disabled={!future.length}
          onClick={() => {
            history([...past, layers]);
            set(future[0]);
            redo(future.slice(1));
            mark(true);
          }}
        >
          ↷
        </Button>
        <Button onClick={() => add("paint")}>{de ? "+ Malebene" : "+ Paint layer"}</Button>
        <Button onClick={() => add("text")}>+ Text</Button>
        <Button onClick={() => add("rect")}>+ ▬</Button>
        <Button onClick={() => add("ellipse")}>+ ●</Button>
        <Button onClick={() => document.getElementById("star-logo")?.click()}>+ Logo</Button>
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
              const img = await image(data);
              if (img.width * img.height > 16777216) throw Error("≤ 16 MP");
              add("image", data);
            });
          }}
        />
        <Button
          disabled={busy}
          onClick={() =>
            run(async () => {
              if (!(await saveDraft())) return;
              mark(false);
              app.notify("success", de ? "Ebenen lokal gespeichert" : "Layers saved locally");
            })
          }
        >
          {de ? "Ebenen speichern" : "Save layers"}
        </Button>
        <Button
          disabled={busy}
          onClick={() =>
            run(async () => {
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
            })
          }
        >
          {de ? "Öffnen" : "Open"}
        </Button>
        <Button
          disabled={!ready || busy}
          onClick={() =>
            run(async () => {
              const out = await save({
                defaultPath: "design.png",
                filters: [{ name: "PNG", extensions: ["png"] }],
              });
              if (out && out.toLowerCase().endsWith(".png")) await api.savePreviewPng(out, await png());
            })
          }
        >
          PNG
        </Button>
        <Button
          appearance="primary"
          disabled={!ready || busy || original || !layers.length}
          onClick={() =>
            run(async () => {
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
            })
          }
        >
          {de ? "Ins Studio übernehmen" : "Apply to Studio"}
        </Button>
      </div>
      <div style={{display:"flex", gap:6, flexWrap:"wrap", alignItems:"center"}}>
        {(["move","brush","eraser","picker","mask","restore"] as Tool[]).map((id,i)=>
          <Button size="small" key={id} appearance={tool===id?"primary":"secondary"}
            disabled={original || busy || (id!=="picker" && (!current || current.locked || current.hidden || ((id==="brush"||id==="eraser") && current.kind!=="paint")))}
            onClick={()=>choose(id)}>
            {(de ? ["Verschieben","Pinsel","Radierer","Pipette","Maskieren","Freilegen"] : ["Move","Brush","Eraser","Pick color","Mask","Reveal"])[i]}
          </Button>)}
        <input type="color" aria-label={de?"Pinselfarbe":"Brush color"} value={ink} onChange={e=>setInk(e.target.value)}/>
        <Slider min={1} max={256} aria-label={de?"Pinselgröße":"Brush width"} value={width} onChange={(_,v)=>setWidth(v.value)} /> {width} px
      </div>
      <div
        style={{
          display: "grid",
          gridTemplateColumns: files.length ? "1fr 1fr 220px" : "1fr 240px",
          gap: 12,
          minHeight: 420,
          flex: 1,
        }}
      >
        <div style={{ minWidth: 0 }}>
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
                if (busy || original || drag.current || e.button !== 0 || !ready) return;
                const rect=e.currentTarget.getBoundingClientRect();
                const x=(e.clientX-rect.left)*w/rect.width,y=(e.clientY-rect.top)*h/rect.height;
                if (tool==="picker") {
                  const rgb=e.currentTarget.getContext("2d")!.getImageData(x,y,1,1).data;
                  const color="#" + Array.from(rgb.slice(0,3)).map(v=>v.toString(16).padStart(2,"0")).join("");
                  setInk(color);
                  if (current && !current.src && current.kind !== "paint") patch({color});
                  choose(current?.kind==="paint"?"brush":"move");
                  return;
                }
                if (!current || current.locked || current.hidden) return;
                if (tool !== "move") {
                  const field=tool==="brush"||tool==="eraser"?"paint":"mask";
                  if (field==="paint" && current.kind!=="paint") return;
                  const path:Stroke={points:[localPoint(current,x,y)],erase:tool==="eraser"||tool==="mask",width:Math.min(512,Math.max(1,width*w/Math.max(1,current.size))),color:ink};
                  stroke.current={id:current.id,field,path};
                  set(layers.map(l=>l===current?{...l,[field]:[...(l[field]??[]),path]}:l));
                  mark(true);
                }
                e.currentTarget.setPointerCapture(e.pointerId);
                drag.current = { x: e.clientX, y: e.clientY, before: layers };
              }}
              onPointerMove={(e) => {
                const d = drag.current;
                if (!d) return;
                const rect = e.currentTarget.getBoundingClientRect();
                if (stroke.current) {
                  const active=stroke.current;
                  const layer=d.before.find(l=>l.id===active.id)!;
                  const point=localPoint(layer,(e.clientX-rect.left)*w/rect.width,(e.clientY-rect.top)*h/rect.height);
                  const last=active.path.points.at(-1)!;
                  if (last[0]===point[0] && last[1]===point[1]) return;
                  const path={...active.path,points:[...active.path.points,point]};
                  active.path=path;
                  set(d.before.map(l=>l===layer?{...l,[active.field]:[...(l[active.field]??[]),path]}:l));
                  return;
                }
                set(
                  d.before.map((l) =>
                    l.id === selected || (!l.locked && current?.group && l.group===current.group)
                      ? {
                          ...l,
                          x: l.x + ((e.clientX - d.x) * w) / rect.width,
                          y: l.y + ((e.clientY - d.y) * h) / rect.height,
                        }
                      : l,
                  ),
                );
                mark(true);
              }}
              onLostPointerCapture={() => {
                const d = drag.current;
                if (d) {
                  history((p) => [...p.slice(-39), d.before]);
                  redo([]);
                  drag.current = undefined;
                  stroke.current = undefined;
                }
              }}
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
                overlay={live ? { name: tex.name, image: live } : undefined}
              />
            </Suspense>
          </div>
        )}
        <div className="stack" style={{ overflowY: "auto", minHeight: 0 }}>
          {layers
            .slice()
            .reverse()
            .map((l) => (
              <Button
                key={l.id}
                appearance={l === current ? "primary" : "secondary"}
                onClick={() => {select(l.id); choose("move")}}
              >
                {l.hidden ? "○ " : ""}
                {l.group && l.group + " / "}{l.name}
              </Button>
            ))}
          {current && (
            <>
              <Checkbox
                label={de ? "Sperren" : "Lock"}
                checked={current.locked}
                onChange={() => patch({ locked: !current.locked })}
              />
              <Checkbox
                label={de ? "Ausblenden" : "Hide"}
                checked={current.hidden}
                onChange={() => patch({ hidden: !current.hidden })}
              />
              <fieldset
                disabled={current.locked}
                style={{ border: 0, padding: 0, display: "grid", gap: 6, minWidth: 0 }}
              >
                <Input value={current.name} onChange={(_, d) => patch({ name: d.value })} />
                <Input placeholder={de?"Gruppe (gemeinsam bewegen)":"Group (move together)"} value={current.group??""} maxLength={32} onChange={(_,d)=>patch({group:d.value})}/>
                {current.group && <Button onClick={()=>change(layers.map(l=>l.group===current.group && !l.locked ? {...l,hidden:!current.hidden}:l))}>
                  {de?"Gruppe ein-/ausblenden":"Toggle group"}
                </Button>}
                {!!current.mask?.length && <Button onClick={()=>patch({mask:[]})}>{de?"Maske löschen":"Clear mask"}</Button>}
                {current.kind!=="paint" && <Checkbox label={de?"Schatten":"Shadow"} checked={!!current.shadow} onChange={()=>patch({shadow:!current.shadow})}/>}
                {current.kind === "text" && (
                  <>
                    <Input value={current.text} onChange={(_, d) => patch({ text: d.value })} />
                    <Select value={current.font} onChange={(_, d) => patch({ font: d.value })}>
                      {["Segoe UI", "Arial", "Impact", "Georgia", "Consolas"].map((f) => (
                        <option key={f}>{f}</option>
                      ))}
                    </Select>
                    <Checkbox label={de?"Fett":"Bold"} checked={current.bold!==false} onChange={()=>patch({bold:current.bold===false})}/>
                    <Checkbox label={de?"Kursiv":"Italic"} checked={!!current.italic} onChange={()=>patch({italic:!current.italic})}/>
                    <input type="color" aria-label={de?"Konturfarbe":"Outline color"} value={current.stroke??"#000000"} onChange={e=>patch({stroke:e.target.value})}/>
                    {range("outline", de ? "Kontur" : "Stroke", 0, 30)}
                  </>
                )}
                {!current.src && current.kind !== "paint" && (
                  <input
                    type="color"
                    value={current.color}
                    onChange={(e) => patch({ color: e.target.value })}
                  />
                )}
                {range("size", de ? "Größe" : "Size", 1, 2 * w)}
                {range("angle", de ? "Winkel" : "Angle", -180, 180)}
                {range("opacity", de ? "Deckkraft" : "Opacity", 0, 100)}
                <Select
                  value={current.blend}
                  onChange={(_, d) => patch({ blend: d.value as GlobalCompositeOperation })}
                >
                  {["source-over", "multiply", "screen", "overlay", "soft-light", "destination-out"].map(
                    (b) => (
                      <option key={b}>{b}</option>
                    ),
                  )}
                </Select>
                <Button onClick={() => patch({ flip: !current.flip })}>{de ? "Spiegeln" : "Mirror"}</Button>
                <div>
                  <Button onClick={() => move(1)}>↑</Button>
                  <Button onClick={() => move(-1)}>↓</Button>
                </div>
                <Button
                  onClick={() => {
                    const id = crypto.randomUUID();
                    change([...layers, { ...current, id, x: current.x + 10 }]);
                    select(id);
                  }}
                >
                  {de ? "Duplizieren" : "Duplicate"}
                </Button>
                <Button onClick={() => change(layers.filter((l) => l !== current))}>
                  {de ? "Löschen" : "Delete"}
                </Button>
              </fieldset>
            </>
          )}
        </div>
      </div>
    </div>
  );
}
