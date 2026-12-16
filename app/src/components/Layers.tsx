import { Button, Checkbox, Input, Select, Slider } from "@fluentui/react-components";
import { lazy, Suspense, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ask, save } from "@tauri-apps/plugin-dialog";
import { api, EncodeOptions, errorMessage, FileRow, StudioTexture } from "../api";
import { useI18n } from "../i18n";
import { useApp } from "../state";

const Model = lazy(() => import("./ModelViewer"));
type Layer = {
  id: string;
  name: string;
  kind: "text" | "image" | "rect" | "ellipse";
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
  const [live, preview] = useState("");
  const [busy, working] = useState(false);
  const [ready, rendered] = useState(false);
  const [dirty, mark] = useState(false);
  const cache = useRef(new Map<string, Promise<HTMLImageElement>>());
  const drag = useRef<{ x: number; y: number; before: Layer[] } | undefined>(undefined);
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
        size: Math.round(w / (kind === "text" ? 12 : 4)),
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
      const ctx = canvas.current!.getContext("2d")!;
      ctx.clearRect(0, 0, w, h);
      ctx.drawImage(base!, 0, 0);
      if (!original)
        layers.forEach((l, i) => {
          if (l.hidden) return;
          ctx.save();
          ctx.translate(l.x, l.y);
          ctx.rotate((l.angle * Math.PI) / 180);
          ctx.scale(l.flip ? -1 : 1, 1);
          ctx.globalAlpha = l.opacity / 100;
          ctx.globalCompositeOperation = l.blend;
          ctx.fillStyle = l.color;
          const s = l.size,
            img = imgs[i];
          if (img) {
            const height = (s * img.height) / img.width;
            ctx.drawImage(img, -s / 2, -height / 2, s, height);
          } else if (l.kind === "text") {
            ctx.textAlign = "center";
            ctx.textBaseline = "middle";
            ctx.font = "bold " + s + "px " + l.font;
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
          ctx.restore();
        });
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
  async function png() {
    const blob = await new Promise<Blob | null>((resolve) => canvas.current!.toBlob(resolve));
    if (!blob) throw Error("PNG");
    return Array.from(new Uint8Array(await blob.arrayBuffer()));
  }
  const discard = () => !dirty || ask(de ? "Ungespeicherte Ebenen verwerfen?" : "Discard unsaved layers?");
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
              await documentStore(key, layers);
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
              const doc = await documentStore(key);
              if (!doc) throw Error(de ? "Keine Ebenen für dieses Original" : "No layers for this original");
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
              await documentStore(key, layers);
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
          <div style={{ position: "relative", width: "100%" }}>
            <canvas
              ref={canvas}
              width={w}
              height={h}
              style={{ width: "100%", touchAction: "none", cursor: "move", background: "#333" }}
              onPointerDown={(e) => {
                if (!current || current.locked || original) return;
                e.currentTarget.setPointerCapture(e.pointerId);
                drag.current = { x: e.clientX, y: e.clientY, before: layers };
              }}
              onPointerMove={(e) => {
                const d = drag.current;
                if (!d) return;
                const rect = e.currentTarget.getBoundingClientRect();
                set(
                  d.before.map((l) =>
                    l.id === selected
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
                }
              }}
            />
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
                onClick={() => select(l.id)}
              >
                {l.hidden ? "○ " : ""}
                {l.name}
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
                {current.kind === "text" && (
                  <>
                    <Input value={current.text} onChange={(_, d) => patch({ text: d.value })} />
                    <Select value={current.font} onChange={(_, d) => patch({ font: d.value })}>
                      {["Segoe UI", "Arial", "Impact", "Georgia", "Consolas"].map((f) => (
                        <option key={f}>{f}</option>
                      ))}
                    </Select>
                    {range("outline", de ? "Kontur" : "Stroke", 0, 30)}
                  </>
                )}
                {!current.src && (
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
