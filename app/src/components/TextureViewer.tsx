import { Button, Checkbox, Field, Select, Slider, Spinner } from "@fluentui/react-components";
import { ArrowDownload20Regular, ArrowReset20Regular } from "@fluentui/react-icons";
import { save } from "@tauri-apps/plugin-dialog";
import { useEffect, useRef, useState } from "react";
import { api, errorMessage, formatBytes, ItemDetail, TextureChannel } from "../api";
import { useI18n } from "../i18n";
import { useApp } from "../state";
import { usePreviewRequest } from "./previewRequests";

type Variation = ItemDetail["variations"][number];
const CHANNELS: TextureChannel[] = ["rgba", "rgb", "alpha", "red", "green", "blue"];
const CHANNEL_LABELS = ["RGBA", "RGB", "Alpha", "R", "G", "B"];

function TextureImage({ variation, index, mip, channel, grid, zoom, x, y }: {
  variation: Variation; index: number; mip: number; channel: TextureChannel;
  grid: boolean; zoom: number; x: number; y: number;
}) {
  const { t } = useI18n();
  const app = useApp();
  const tex = variation.textures[index];
  const result = usePreviewRequest(
    tex ? JSON.stringify([app.project?.id, app.dataVersion, variation.file.id, index, mip, channel]) : null,
    () => api.clothingTextureView(variation.file.id, index, mip, channel, 2048),
  );
  return <div className={"texture-stage" + (grid ? " checkerboard" : "")}>
    {result?.value ? <img draggable={false} src={result.value} alt={tex.name}
      style={{ transform: "translate(" + x + "px," + y + "px) scale(" + zoom + ")" }} />
      : result?.error || !tex ? <span role="status">{result?.error ?? variation.file.parseError ?? t("preview.loadError")}</span>
      : <Spinner size="small" label={t("preview.textureLoading")} />}
  </div>;
}

function useLiveDictionary(variation: Variation, enabled = true) {
  const app = useApp();
  const result = usePreviewRequest(enabled ? JSON.stringify([app.project?.id, app.dataVersion, variation.file.id]) : null,
    () => api.clothingTextureMetadata(variation.file.id));
  return result?.value ? { ...variation, textures: result.value } : variation;
}

export default function TextureViewer({ variations, active: selected }: { variations: Variation[]; active: Variation }) {
  const { t } = useI18n();
  const app = useApp();
  const [selectedIndex, setIndex] = useState(0);
  const [mip, setMip] = useState(0);
  const [channel, setChannel] = useState<TextureChannel>("rgba");
  const [grid, setGrid] = useState(true);
  const [compare, setCompare] = useState(false);
  const [secondFile, setSecondFile] = useState<number>();
  const [compareIndex, setSecondIndex] = useState(0);
  const [zoom, setZoom] = useState(1);
  const [pan, setPan] = useState({ x: 0, y: 0 });
  const drag = useRef<{ x: number; y: number } | null>(null);
  const surfaces = useRef<HTMLDivElement>(null);
  const active = useLiveDictionary(selected);
  const index = Math.min(selectedIndex, Math.max(0, active.textures.length - 1));
  const tex = active.textures[index];
  const comparison = variations.find((v) => v.file.id === secondFile)
    ?? variations.find((v) => v.file.id !== active.file.id) ?? active;
  const second = useLiveDictionary(comparison, compare && comparison.file.id !== active.file.id);
  const secondIndex = Math.min(compareIndex, Math.max(0, second.textures.length - 1));
  const secondTex = second.textures[secondIndex];
  const levels = Math.min(16, tex?.levels ?? 0, compare ? secondTex?.levels || 16 : 16);
  const selectedMip = Math.min(mip, Math.max(levels - 1, 0));
  const reset = () => { setZoom(1); setPan({ x: 0, y: 0 }); };
  const zoomBy = (factor: number) => setZoom((z) => Math.min(8, Math.max(.25, z * factor)));
  useEffect(() => {
    const element = surfaces.current;
    if (!element) return;
    const wheel = (event: WheelEvent) => {
      if (!event.ctrlKey && !event.metaKey && !event.altKey) return;
      event.preventDefault();
      zoomBy(event.deltaY < 0 ? 1.15 : 1 / 1.15);
    };
    element.addEventListener("wheel", wheel, { passive: false });
    return () => element.removeEventListener("wheel", wheel);
  }, []);

  const exportPng = async () => {
    if (!tex) return;
    try {
      const path = await save({ defaultPath: tex.name + ".png", filters: [{ name: "PNG", extensions: ["png"] }] });
      if (path) {
        await api.clothingTextureView(active.file.id, index, selectedMip, channel, undefined, path);
        app.notify("success", t("studio.exported"), path);
      }
    } catch (e) { app.notify("error", errorMessage(e)); }
  };

  return <>
    <div className="preview-controls">
      <Field label={t("preview.entry")}>
        <Select value={index} disabled={!tex} onChange={(e) => { setIndex(Number(e.target.value)); setMip(0); }}>
          {active.textures.map((entry, i) => <option key={i} value={i}>{entry.name}</option>)}
        </Select>
      </Field>
      <Field label={t("preview.mip")}>
        <Select value={selectedMip} disabled={!levels} onChange={(e) => setMip(Number(e.target.value))}>
          {Array.from({ length: levels }, (_, i) => <option key={i} value={i}>{i}</option>)}
        </Select>
      </Field>
      <Field label={t("preview.channel")}>
        <Select value={channel} onChange={(e) => setChannel(e.target.value as TextureChannel)}>
          {CHANNELS.map((c, i) => <option key={c} value={c}>{CHANNEL_LABELS[i]}</option>)}
        </Select>
      </Field>
    </div>
    {compare && <div className="preview-controls preview-compare">
      <Field label={t("preview.secondVariant")}>
        <Select value={second.file.id} onChange={(e) => { setSecondFile(Number(e.target.value)); setSecondIndex(0); }}>
          {variations.map((v) => <option key={v.file.id} value={v.file.id}>{v.file.fileName}</option>)}
        </Select>
      </Field>
      <Field label={t("preview.secondEntry")}>
        <Select value={secondIndex} onChange={(e) => setSecondIndex(Number(e.target.value))}>
          {second.textures.map((entry, i) => <option key={i} value={i}>{entry.name}</option>)}
        </Select>
      </Field>
    </div>}
    <div className="texture-surfaces" ref={surfaces} tabIndex={0} role="group" aria-label={t("preview.texture")}
      onKeyDown={(e) => {
        if (e.key === "+" || e.key === "=") zoomBy(1.25);
        else if (e.key === "-") zoomBy(.8);
        else if (e.key === "0") reset();
        else if (["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"].includes(e.key)) {
          setPan(({ x, y }) => ({
            x: x + (e.key === "ArrowLeft" ? -20 : e.key === "ArrowRight" ? 20 : 0),
            y: y + (e.key === "ArrowUp" ? -20 : e.key === "ArrowDown" ? 20 : 0),
          }));
        } else return;
        e.preventDefault();
      }}
      onPointerDown={(e) => {
        if (e.button !== 0) return;
        e.currentTarget.setPointerCapture(e.pointerId);
        drag.current = { x: e.clientX - pan.x, y: e.clientY - pan.y };
      }}
      onPointerMove={(e) => { if (drag.current) setPan({ x: e.clientX - drag.current.x, y: e.clientY - drag.current.y }); }}
      onLostPointerCapture={() => { drag.current = null; }}>
      <TextureImage variation={active} index={index} mip={selectedMip} channel={channel} grid={grid} zoom={zoom} {...pan} />
      {compare && <TextureImage variation={second} index={secondIndex} mip={selectedMip} channel={channel} grid={grid} zoom={zoom} {...pan} />}
    </div>
    <div className="preview-controls">
      <Checkbox checked={grid} label={t("preview.grid")} onChange={(_, d) => setGrid(d.checked === true)} />
      <Checkbox checked={compare} label={t("preview.compare")} onChange={(_, d) => setCompare(d.checked === true)} />
      <Slider aria-label={t("preview.zoom")} min={25} max={800} value={Math.round(zoom * 100)} onChange={(_, d) => setZoom(d.value / 100)} />
      <span className="muted">{Math.round(zoom * 100)}%</span>
      <Button size="small" icon={<ArrowReset20Regular />} onClick={reset} title={t("preview.reset")} aria-label={t("preview.reset")} />
      <Button size="small" icon={<ArrowDownload20Regular />} disabled={!tex} onClick={() => void exportPng()}>{t("preview.export")}</Button>
    </div>
    {tex && <div className="preview-meta muted">
      {Math.max(1, tex.width >> selectedMip)}×{Math.max(1, tex.height >> selectedMip)} · {tex.format} · {tex.levels} Mips · {formatBytes(active.file.size)}
      {tex.dataSize !== null && " (YTD) · " + formatBytes(tex.dataSize)}
      {compare && secondTex && " / " + secondTex.width + "×" + secondTex.height + " · " + secondTex.format + " · " + secondTex.levels + " Mips"}
    </div>}
  </>;
}
