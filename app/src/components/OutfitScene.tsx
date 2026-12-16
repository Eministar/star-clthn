import { Button, Checkbox, Slider } from "@fluentui/react-components";
import { save } from "@tauri-apps/plugin-dialog";
import { useEffect, useRef, useState } from "react";
import { createViewer, applyMaterials } from "./ModelViewer";
import { api, errorMessage, PreviewGeometry } from "../api";
import type { Part } from "../pages/Outfits";
import { useI18n } from "../i18n";

export default function OutfitScene({ parts }: { parts: Part[] }) {
  const host = useRef<HTMLDivElement>(null);
  const viewer = useRef<ReturnType<typeof createViewer> | null>(null);
  const [error, setError] = useState("");
  const [ready, setReady] = useState(false);
  const [light, setLight] = useState(100);
  const [bg, setBg] = useState("#242932");
  const [ortho, setOrtho] = useState(false);
  const [wire, setWire] = useState(false);
  const { lang } = useI18n();
  const de = lang === "de";
  useEffect(() => {
    try {
      viewer.current = createViewer(host.current!, () => setError("WebGL"));
      Object.assign(viewer.current.canvas.style, { width: "100%", height: "100%", display: "block" });
    } catch (e) {
      setError(errorMessage(e));
    }
    return () => {
      viewer.current?.dispose();
      viewer.current = null;
    };
  }, []);
  useEffect(() => {
    viewer.current?.configure(ortho, light, bg);
  }, [ortho, light, bg]);
  useEffect(() => {
    const v = viewer.current;
    if (!v) return;
    let live = true;
    const clean: (() => void)[] = [];
    setReady(false);
    setError("");
    v.clear();
    async function load() {
      const meshes: PreviewGeometry["meshes"] = [];
      const groups = [];
      let bytes = 0;
      for (const part of parts) {
        if (!live || part.hidden) continue;
        const id = part.detail.drawables[0].id;
        const info = await api.clothingModelInfo(id);
        if (!live) return;
        if (info.length !== 1 || !info[0].lods.length)
          throw Error(de ? "Modell nicht eindeutig" : "Ambiguous model");
        const geo = await api.clothingModelGeometry(id, 0, info[0].lods[0]);
        if (!live) return;
        const maps = await api.clothingModelTextures(id, 0, part.variantId);
        if (!live) return;
        bytes +=
          geo.meshes.reduce((n, m) => n + m.vertices.length + m.indices.length, 0) +
          Object.values(maps.images).reduce((n, s) => n + s.length, 0);
        if (bytes > 128 * 1024 * 1024)
          throw Error(de ? "Outfit zu groß für die Vorschau" : "Outfit exceeds preview budget");
        groups.push({ start: meshes.length, count: geo.meshes.length, maps });
        meshes.push(...geo.meshes);
      }
      if (!live || !meshes.length) return;
      v!.setGeometry({ meshes, lod: "", warnings: [] });
      for (const { start, count, maps } of groups)
        clean.push(
          applyMaterials(
            v!,
            maps,
            true,
            true,
            true,
            () => setError("Texture"),
            v!.group.children.slice(start, start + count),
          ),
        );
      setError(groups.flatMap((g) => g.maps.warnings).join(" · "));
      setReady(true);
    }
    void load().catch((e) => {
      if (live) setError(errorMessage(e));
    });
    return () => {
      live = false;
      clean.forEach((f) => f());
      v.clear();
    };
  }, [parts, de]);
  useEffect(() => {
    const v = viewer.current;
    if (v) {
      for (const m of v.group.children)
        if ("material" in m) (m.material as { wireframe: boolean }).wireframe = wire;
      v.refresh();
    }
  }, [wire, ready]);
  const screenshot = async () => {
    try {
      const img = await viewer.current?.screenshot();
      if (!img) return;
      const path = await save({ defaultPath: "outfit.png", filters: [{ name: "PNG", extensions: ["png"] }] });
      if (path) await api.savePreviewPng(path, Array.from(new Uint8Array(await img.arrayBuffer())));
    } catch (e) {
      setError(errorMessage(e));
    }
  };
  return (
    <div className="stack" style={{ minHeight: 0 }}>
      <div
        className="outfit-host"
        ref={host}
        style={{
          position: "relative",
          flex: 1,
          minHeight: 250,
          overflow: "hidden",
          background: bg,
          borderRadius: 6,
        }}
      />
      {error && (
        <div role="alert" style={{ maxHeight: 80, overflow: "auto" }}>
          {error}
        </div>
      )}
      <div style={{ display: "flex", flexWrap: "wrap", gap: 5 }}>
        {(["front", "back", "left", "right", "reset"] as const).map((view, i) => (
          <Button size="small" key={view} onClick={() => viewer.current?.setView(view)}>
            {de ? ["Vorne", "Hinten", "Links", "Rechts", "Zurücksetzen"][i] : view}
          </Button>
        ))}
        <Button size="small" disabled={!ready} onClick={screenshot}>
          PNG
        </Button>
        <Checkbox label="Ortho" checked={ortho} onChange={() => setOrtho(!ortho)} />
        <Checkbox label="Wireframe" checked={wire} onChange={() => setWire(!wire)} />
        <Slider
          min={10}
          max={200}
          value={light}
          onChange={(_, d) => setLight(d.value)}
          aria-label={de ? "Licht" : "Light"}
        />
        <input type="color" value={bg} onChange={(e) => setBg(e.target.value)} />
      </div>
    </div>
  );
}
