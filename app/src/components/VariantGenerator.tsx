import { useEffect, useState } from "react";
import { Button, Checkbox, Field, Input, Radio, RadioGroup, Slider, Spinner } from "@fluentui/react-components";
import { Add20Regular, Dismiss16Regular, Image20Regular } from "@fluentui/react-icons";
import { open } from "@tauri-apps/plugin-dialog";
import { api, errorMessage, GenerateRecipe } from "../api";
import { useI18n } from "../i18n";

export interface GeneratorSource { key: string; file: string; label: string }
export interface GeneratedRow { sourceKey: string; path: string; label: string }

const baseName = (p: string) => p.split(/[\\/]/).pop() ?? p;

/** Recolours the selected variants and places a logo. Hands new files to the variant editor, writes nothing to the pack. */
export function VariantGenerator({ sources, free, onDone, onCancel }: {
  sources: GeneratorSource[]; free: number; onDone: (rows: GeneratedRow[], replace: boolean) => void; onCancel: () => void;
}) {
  const { t } = useI18n();
  const [colors, setColors] = useState<{ name: string; hex: string }[]>([{ name: "", hex: "#1f3a6e" }]);
  const [only, setOnly] = useState<{ hex: string; tolerance: number } | null>(null);
  const [logo, setLogo] = useState<{ path: string; x: number; y: number; width: number } | null>(null);
  const [replace, setReplace] = useState(false);
  const [originals, setOriginals] = useState<string[]>([]);
  const [images, setImages] = useState<string[]>([]);
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(false);
  const [busy, setBusy] = useState(false);

  const recipe: GenerateRecipe = { colors, only, logo };
  const files = sources.map((s) => s.file);
  const sourceKey = JSON.stringify(files);
  const request = JSON.stringify([files, recipe]);
  const count = sources.length * Math.max(1, colors.length);
  const ready = sources.length > 0 && (colors.length > 0 || !!logo);
  const swap = replace && colors.length <= 1;
  const tooMany = !swap && count > free;

  useEffect(() => {
    setError("");
    if (!ready) { setImages([]); setLoading(false); return; }
    let live = true;
    setLoading(true);
    const timer = setTimeout(() => {
      api.previewGenerated(files, recipe)
        .then((v) => live && setImages(v))
        .catch((e) => { if (live) { setImages([]); setError(errorMessage(e)); } })
        .finally(() => live && setLoading(false));
    }, 250);
    return () => { live = false; clearTimeout(timer); };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [request, ready]);

  // The originals stay visible so the eyedropper can pick the colour to replace.
  useEffect(() => {
    let live = true;
    setOriginals([]);
    if (files.length) api.previewGenerated(files, { colors: [], only: null, logo: null })
      .then((v) => live && setOriginals(v)).catch(() => {}); // the result preview reports the same file error
    return () => { live = false; };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [sourceKey]);

  const create = async () => {
    setBusy(true);
    try {
      const made = await api.stageGenerated(files, recipe);
      onDone(made.map((g) => ({
        sourceKey: sources[g.source].key,
        path: g.path,
        label: [sources[g.source].label, g.label].filter(Boolean).join(" "),
      })), swap);
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(false);
    }
  };
  const pickLogo = async () => {
    const path = await open({ filters: [{ name: "Logo", extensions: ["png", "webp", "jpg", "jpeg", "tga", "bmp", "dds"] }] });
    if (typeof path === "string") setLogo((l) => ({ x: 0.5, y: 0.5, width: 0.2, ...l, path }));
  };
  const slider = (key: "x" | "y" | "width", min: number) => logo && <Field label={`${t(`generate.${key}`)} ${Math.round(logo[key] * 100)} %`}>
    <Slider size="small" min={min} max={100} value={Math.round(logo[key] * 100)}
      onChange={(_, d) => setLogo({ ...logo, [key]: d.value / 100 })} />
  </Field>;

  return <section className="variant-generator" aria-label={t("generate.title")}>
    <div className="generator-options">
      <strong>{t("generate.colors")}</strong>
      {colors.map((c, i) => <div className="generator-row" key={i}>
        <input type="color" value={c.hex} aria-label={`${t("generate.color")} ${i + 1}`}
          onChange={(e) => setColors(colors.map((x, j) => (j === i ? { ...x, hex: e.target.value } : x)))} />
        <Input size="small" value={c.name} placeholder={t("generate.colorName")} aria-label={`${t("generate.colorName")} ${i + 1}`}
          onChange={(_, d) => setColors(colors.map((x, j) => (j === i ? { ...x, name: d.value } : x)))} />
        <Button size="small" appearance="subtle" icon={<Dismiss16Regular />} aria-label={`${t("common.remove")} ${i + 1}`}
          onClick={() => setColors(colors.filter((_, j) => j !== i))} />
      </div>)}
      <Button size="small" icon={<Add20Regular />} disabled={colors.length >= 26}
        onClick={() => setColors([...colors, { name: "", hex: "#7a1f1f" }])}>{t("generate.addColor")}</Button>
      {colors.length > 0 && <Checkbox checked={!!only} label={t("generate.only")}
        onChange={(_, d) => setOnly(d.checked === true ? { hex: "#808080", tolerance: 0.2 } : null)} />}
      {only && colors.length > 0 && <div className="generator-row">
        <input type="color" value={only.hex} aria-label={t("generate.only")} title={t("generate.pipette")}
          onChange={(e) => setOnly({ ...only, hex: e.target.value })} />
        <Slider size="small" min={0} max={100} value={Math.round(only.tolerance * 100)} aria-label={t("generate.tolerance")}
          onChange={(_, d) => setOnly({ ...only, tolerance: d.value / 100 })} />
        <span className="muted">{t("generate.tolerance")} {Math.round(only.tolerance * 100)} %</span>
      </div>}
      <strong>Logo</strong>
      <div className="generator-row">
        <Button size="small" icon={<Image20Regular />} onClick={() => void pickLogo()}>{logo ? baseName(logo.path) : t("generate.pickLogo")}</Button>
        {logo && <Button size="small" appearance="subtle" icon={<Dismiss16Regular />} aria-label={`${t("common.remove")} Logo`} onClick={() => setLogo(null)} />}
      </div>
      {slider("x", 0)}{slider("y", 0)}{slider("width", 1)}
      <RadioGroup value={swap ? "replace" : "append"} onChange={(_, d) => setReplace(d.value === "replace")}>
        <Radio value="append" label={t("generate.append")} />
        <Radio value="replace" disabled={colors.length > 1} label={t("generate.replace")} />
      </RadioGroup>
    </div>
    <div className="generator-results">
      <div className="generator-images" aria-busy={loading}>
        {originals.map((src, i) => <figure key={"o" + i}>
          <img src={src} alt="" />
          <figcaption className="truncate muted">{["Original", sources[i]?.label].filter(Boolean).join(" ")}</figcaption>
        </figure>)}
        {images.map((src, i) => <figure key={i} data-result>
          <img src={src} alt="" />
          <figcaption className="truncate">{[sources[Math.floor(i / Math.max(1, colors.length))]?.label, colors[i % Math.max(1, colors.length)]?.name].filter(Boolean).join(" ") || i + 1}</figcaption>
        </figure>)}
        {loading && !images.length && <Spinner size="small" />}
      </div>
      {!sources.length && <div className="muted">{t("generate.select")}</div>}
      {tooMany && <div role="alert">{t("generate.tooMany", { n: count, free })}</div>}
      {error && <div role="alert">{error}</div>}
      <div className="generator-row">
        <Button appearance="primary" disabled={!ready || busy || loading || tooMany || !!error} icon={busy ? <Spinner size="tiny" /> : undefined} onClick={() => void create()}>
          {t("generate.create", { n: count })}
        </Button>
        <Button onClick={onCancel}>{t("common.cancel")}</Button>
      </div>
    </div>
  </section>;
}
