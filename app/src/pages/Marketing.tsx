import { ShowroomTabs } from "../components/common";
import { Button, Checkbox, Field, Input, ProgressBar, Select, Slider, Spinner } from "@fluentui/react-components";
import { Checkmark20Regular, ChevronLeft20Regular, ChevronRight20Regular, Dismiss16Regular, Image20Regular } from "@fluentui/react-icons";
import { invoke } from "@tauri-apps/api/core";
import { ask, open } from "@tauri-apps/plugin-dialog";
import { useEffect, useRef, useState } from "react";
import { api, errorMessage, ItemDetail, ItemRow, itemName } from "../api";
import { Brand, createStudio, loadImage, Scene, Subject } from "../components/marketing";
import { useI18n } from "../i18n";
import { useApp } from "../state";
import { Thumbnail } from "./Outfits";

type Outfit = { id: string; document: { name: string }; picks: ({ itemId: number; variantId?: number } | null)[] };
type Entry = { key: string; name: string; item?: ItemRow; outfit?: Outfit };
type Saved = { id: string; name: string; scene: Scene };
type Store = { brands: Brand[]; templates: Saved[]; brand: string; scene: Scene };
type FileType = "png" | "jpeg" | "webp";

const BASE: Scene = {
  width: 1920, height: 1080, content: "turn", background: "gradient", from: "#2b303a", to: "#0a0c10",
  text: "#ffffff", showTitle: true, shadow: true, light: 110, signature: false,
};
const look = (from: string, to: string, text: string) => ({ background: "gradient" as const, from, to, text });
const TEMPLATES: [string, string, Partial<Scene>][] = [
  ["Dunkles Studio", "Dark studio", { ...look("#2b303a", "#0a0c10", "#ffffff"), content: "turn" }],
  ["Helles Studio", "Bright studio", { ...look("#ffffff", "#d3d8e0", "#15181d"), content: "turn" }],
  ["Dienstbekleidung", "Duty wear", { ...look("#21477a", "#070e1b", "#ffffff"), content: "frontBack" }],
  ["Einsatz oliv", "Field olive", { ...look("#5a6244", "#14170e", "#f2f0e4"), content: "frontBack" }],
  ["Sandstein", "Sandstone", { ...look("#efe4d0", "#b69c74", "#2a2118"), content: "frontBack" }],
  ["Violette Nacht", "Violet night", { ...look("#5b2a8f", "#0b0718", "#f4ecff"), content: "front" }],
  ["Alle Varianten", "All variants", { ...look("#2b303a", "#0a0c10", "#ffffff"), content: "variants" }],
  ["Freisteller", "Cut-out", { background: "transparent", content: "front", showTitle: false, text: "#15181d" }],
];
const FORMATS: [string, number, number][] = [
  ["Full HD", 1920, 1080], ["1440p", 2560, 1440], ["4K", 3840, 2160],
  ["Quadrat / Square", 1080, 1080], ["Instagram 4:5", 1080, 1350], ["Banner", 1600, 500],
];
const FONTS = ["Segoe UI", "Arial", "Impact", "Georgia", "Consolas"];

async function readImage(file: File) {
  if (file.size > 8 * 1024 * 1024 || !/^image\/(png|jpeg|webp|svg\+xml)$/.test(file.type)) throw Error("PNG, JPG, WEBP, SVG ≤ 8 MiB");
  const data = await new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = () => reject(reader.error);
    reader.readAsDataURL(file);
  });
  await loadImage(data);
  return data;
}

function ImagePick({ label, value, change }: { label: string; value?: string; change: (v?: string) => void }) {
  const app = useApp();
  const { t } = useI18n();
  const input = useRef<HTMLInputElement>(null);
  return <div className="marketing-row">
    <Button size="small" icon={<Image20Regular />} onClick={() => input.current?.click()}>{label}</Button>
    <input ref={input} hidden type="file" aria-label={label} accept="image/png,image/jpeg,image/webp,image/svg+xml" onChange={(e) => {
      const file = e.target.files?.[0];
      e.target.value = "";
      if (file) readImage(file).then(change).catch((x) => app.notify("error", errorMessage(x)));
    }} />
    {value && <><img src={value} alt="" height={24} /><Button size="small" appearance="subtle" icon={<Dismiss16Regular />}
      aria-label={`${t("common.remove")} ${label}`} onClick={() => change(undefined)} /></>}
  </div>;
}

export function MarketingPage() {
  const app = useApp();
  const { lang } = useI18n();
  if (!app.project) return <div className="page">{lang === "de" ? "Bitte zuerst ein Projekt öffnen." : "Open a project first."}</div>;
  return <Studio key={app.project.id + ":" + app.dataVersion} />;
}

function Studio() {
  const app = useApp();
  const { t, lang } = useI18n();
  const de = lang === "de";
  const [q, setQ] = useState("");
  const [offset, setOffset] = useState(0);
  const [rows, setRows] = useState<ItemRow[]>([]);
  const [total, setTotal] = useState(0);
  const [outfits, setOutfits] = useState<Outfit[]>([]);
  const [chosen, choose] = useState<Entry[]>([]);
  const [focus, setFocus] = useState("");
  const [scene, setScene] = useState<Scene>(BASE);
  const [brands, setBrands] = useState<Brand[]>([]);
  const [brandId, setBrand] = useState("");
  const [templates, setTemplates] = useState<Saved[]>([]);
  const [ready, setReady] = useState(false);
  const [name, setName] = useState("");
  const [each, setEach] = useState(false);
  const [wanted, setType] = useState<FileType>("png");
  const [image, setImage] = useState("");
  const [error, setError] = useState("");
  const [drawing, setDrawing] = useState(false);
  const [progress, setProgress] = useState<{ done: number; total: number } | null>(null);
  const studio = useRef<ReturnType<typeof createStudio> | null>(null);
  const stop = useRef(false);
  const report = (e: unknown) => app.notify("error", errorMessage(e));
  const brand = brands.find((b) => b.id === brandId);
  const active = chosen.find((c) => c.key === focus) ?? chosen[0];
  const type = wanted === "jpeg" && scene.background === "transparent" ? "png" : wanted; // JPEG has no alpha
  const update = (patch: Partial<Scene>) => setScene((s) => ({ ...s, ...patch }));
  const editBrand = (patch: Partial<Brand>) => setBrands((all) => all.map((b) => (b.id === brandId ? { ...b, ...patch } : b)));

  useEffect(() => {
    try { studio.current = createStudio(); } catch (e) { setError(errorMessage(e)); }
    invoke<Outfit[]>("list_outfits").then(setOutfits).catch(report);
    invoke<Partial<Store> | null>("marketing_read").then((s) => {
      setBrands(s?.brands ?? []);
      setTemplates(s?.templates ?? []);
      setBrand(s?.brand ?? "");
      setScene({ ...BASE, ...s?.scene });
      setReady(true); // an unreadable file stays untouched because nothing is saved before this
    }).catch(report);
    return () => { stop.current = true; studio.current?.dispose(); };
  }, []);
  useEffect(() => {
    if (!ready) return;
    const timer = setTimeout(() => void invoke("marketing_save", { document: { brands, templates, brand: brandId, scene } satisfies Store }).catch(report), 600);
    return () => clearTimeout(timer);
  }, [ready, brands, templates, brandId, scene]);
  useEffect(() => {
    let live = true;
    const timer = setTimeout(() => api.listItems({ search: q || undefined }, offset, 40)
      .then((p) => { if (live) { setRows(p.rows); setTotal(p.total); } }).catch(report), 180);
    return () => { live = false; clearTimeout(timer); };
  }, [q, offset]);

  /** One subject per image. */
  const subjects = async (entry: Entry, single: boolean): Promise<Subject[]> => {
    const model = (d: ItemDetail) => {
      if (d.drawables.length !== 1) throw Error(de ? "Kein eindeutiges Modell" : "Ambiguous model");
      return d.drawables[0].id;
    };
    if (entry.outfit) {
      const pieces = [];
      for (const pick of entry.outfit.picks) {
        if (!pick) throw Error(de ? "Outfit unvollständig" : "Outfit incomplete");
        const detail = await api.getItem(pick.itemId);
        // Props are stored relative to their bone and would float at the origin.
        if (detail.item.kind === "component") pieces.push({ model: model(detail), variant: pick.variantId });
      }
      if (!pieces.length) throw Error(de ? "Outfit enthält nur Props" : "Outfit has props only");
      return [{ title: entry.name, looks: [{ label: entry.name, pieces }] }];
    }
    const detail = await api.getItem(entry.item!.id);
    const id = model(detail);
    // Display names are optional. Packs the variant manager cannot read still render with letters.
    const named = await api.variantTargetForItem(detail.item.id).then(api.variantInfo).catch(() => null);
    const label = (letter: string | null) => named?.variants.find((v) => v.letter === letter)?.label || letter?.toUpperCase() || "";
    const looks = detail.variations.length
      ? detail.variations.map((v) => ({ label: label(v.file.textureLetter), pieces: [{ model: id, variant: v.file.id }] }))
      : [{ label: "", pieces: [{ model: id }] }];
    return single && scene.content !== "variants"
      ? looks.map((l) => ({ title: [entry.name, l.label].filter(Boolean).join(" · "), looks: [l] }))
      : [{ title: entry.name, looks }];
  };

  const request = JSON.stringify([active?.key, scene, brand]);
  useEffect(() => {
    setError("");
    if (!active || progress) { if (!active) setImage(""); return; }
    let live = true;
    const timer = setTimeout(async () => {
      setDrawing(true);
      try {
        const [subject] = await subjects(active, false);
        const canvas = live && await studio.current?.render(subject, scene, brand, Math.min(1, 1100 / Math.max(scene.width, scene.height)));
        if (live && canvas) setImage(canvas.toDataURL());
      } catch (e) {
        if (live) { setImage(""); setError(errorMessage(e)); }
      } finally {
        if (live) setDrawing(false);
      }
    }, 250);
    return () => { live = false; clearTimeout(timer); };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [request, !progress]);

  const toggle = (entry: Entry) => {
    setFocus(entry.key);
    choose((all) => all.some((c) => c.key === entry.key) ? all.filter((c) => c.key !== entry.key) : [...all, entry]);
  };
  const itemEntry = (item: ItemRow): Entry => ({ key: "i" + item.id, name: item.label || itemName(item), item });
  const chooseAll = async () => {
    try {
      const all: ItemRow[] = [];
      for (let at = 0; at < 500; at += 100) {
        const page = await api.listItems({ search: q || undefined }, at, 100);
        all.push(...page.rows);
        if (at + 100 >= page.total) break;
      }
      choose((now) => [...now, ...all.filter((i) => i.hasModel && !now.some((c) => c.key === "i" + i.id)).map(itemEntry)]);
      if (total > 500) app.notify("info", de ? "Die ersten 500 Treffer sind ausgewählt" : "The first 500 results are selected");
    } catch (e) { report(e); }
  };
  const exportAll = async () => {
    const dir = await open({ directory: true });
    if (typeof dir !== "string" || !studio.current) return;
    stop.current = false;
    let saved = 0;
    const failed: string[] = [];
    setProgress({ done: 0, total: chosen.length });
    for (const [i, entry] of chosen.entries()) {
      try {
        for (const subject of await subjects(entry, each)) {
          if (stop.current) break;
          const canvas = await studio.current.render(subject, scene, brand);
          const file = [subject.title, entry.item?.collection].filter(Boolean).join(" ").replace(/ · /g, " ");
          await invoke("marketing_export", { dir, name: file, image: canvas.toDataURL("image/" + type, .92) });
          saved++;
        }
      } catch (e) {
        failed.push(`${entry.name}: ${errorMessage(e)}`);
      }
      if (stop.current) break;
      setProgress({ done: i + 1, total: chosen.length });
    }
    setProgress(null);
    app.notify(failed.length ? "warning" : "success",
      stop.current ? (de ? `Abgebrochen, ${saved} Bilder gespeichert` : `Cancelled, ${saved} images saved`)
        : (de ? `${saved} Bilder gespeichert` : `${saved} images saved`),
      failed.slice(0, 8).join("\n") || undefined);
  };
  const addTemplate = () => {
    setTemplates([...templates, { id: crypto.randomUUID(), name: name.trim(), scene }]);
    setName("");
  };
  const preset = FORMATS.findIndex(([, w, h]) => w === scene.width && h === scene.height);
  const side = (key: "width" | "height", label: string) => <Input size="small" type="number" aria-label={label} value={String(scene[key])}
    onChange={(_, d) => { const v = Math.round(+d.value); if (v >= 1 && v <= 4096) update({ [key]: v }); }} />;
  const colour = (key: "from" | "to" | "text", label: string) => <label className="marketing-row">
    <input type="color" value={scene[key]} onChange={(e) => update({ [key]: e.target.value })} />{label}
  </label>;
  const small = scene.width < 256 || scene.height < 256;

  return <div className="page stack outfit-page">
    <header className="outfit-actions">
      <ShowroomTabs page="marketing" />
      {progress ? <>
        <ProgressBar className="marketing-progress" value={progress.done} max={progress.total} aria-label="Export" />
        <span role="status">{progress.done} / {progress.total}</span>
        <Button onClick={() => { stop.current = true; }}>{t("common.cancel")}</Button>
      </> : <Button appearance="primary" disabled={!chosen.length || !ready || small} onClick={() => void exportAll().catch(report)}>
        {de ? `Exportieren (${chosen.length})` : `Export (${chosen.length})`}
      </Button>}
    </header>
    <div className="outfit-workspace marketing-workspace">
      <aside className="outfit-sidebar">
        <h2>{de ? "Kleidung" : "Clothing"} <span>{total}</span></h2>
        <Input aria-label={de ? "Kleidung durchsuchen" : "Search clothing"} placeholder={de ? "Slot, Name, Resource" : "Slot, name, resource"}
          value={q} onChange={(_, d) => { setQ(d.value); setOffset(0); }} />
        <div className="marketing-row">
          <Button size="small" disabled={!total || !!progress} onClick={() => void chooseAll()}>{de ? "Alle Treffer" : "All results"}</Button>
          <Button size="small" disabled={!chosen.length || !!progress} onClick={() => choose([])}>{de ? "Auswahl leeren" : "Clear"}</Button>
        </div>
        <div className="outfit-list" key={offset + "/" + q}>
          {!q && !offset && outfits.map((o) => {
            const entry: Entry = { key: "o" + o.id, name: o.document.name, outfit: o };
            const on = chosen.some((c) => c.key === entry.key);
            return <button key={entry.key} className="outfit-choice" aria-pressed={on} disabled={!!progress} onClick={() => toggle(entry)}>
              <span className="outfit-caption"><strong>{entry.name}</strong><small>Outfit · {o.picks.length}</small></span>
              {on && <Checkmark20Regular />}
            </button>;
          })}
          {rows.map((item) => {
            const entry = itemEntry(item), on = chosen.some((c) => c.key === entry.key);
            return <button key={entry.key} className="outfit-choice" aria-pressed={on} disabled={!item.hasModel || !!progress} onClick={() => toggle(entry)}>
              <Thumbnail item={item} />
              <span className="outfit-caption"><strong>{entry.name}</strong><small>{item.collection} · {item.textureCount} Var.</small></span>
              {on && <Checkmark20Regular />}
            </button>;
          })}
          {!rows.length && <p className="muted">{de ? "Keine Treffer" : "No results"}</p>}
        </div>
        <div className="outfit-pager">
          <Button size="small" icon={<ChevronLeft20Regular />} aria-label={de ? "Zurück" : "Previous"} disabled={!offset} onClick={() => setOffset(offset - 40)} />
          <span>{Math.min(offset + 1, total)}–{Math.min(offset + 40, total)} / {total}</span>
          <Button size="small" icon={<ChevronRight20Regular />} aria-label={de ? "Weiter" : "Next"} disabled={offset + 40 >= total} onClick={() => setOffset(offset + 40)} />
        </div>
      </aside>
      <section className="outfit-stage marketing-stage" aria-busy={drawing}>
        <div className="marketing-preview">
          {image ? <img src={image} alt={de ? "Vorschau" : "Preview"} data-request={drawing ? "" : request} />
            : !drawing && <span className="muted">{active ? "" : de ? "Wähle links Kleidung oder ein Outfit aus" : "Choose clothing or an outfit on the left"}</span>}
          {drawing && <Spinner size="small" className="marketing-busy" />}
        </div>
        {error && <div role="alert">{error}</div>}
        {chosen.length > 1 && <Select aria-label={de ? "Vorschau für" : "Preview for"} value={active?.key} onChange={(_, d) => setFocus(d.value)}>
          {chosen.map((c) => <option key={c.key} value={c.key}>{c.name}</option>)}
        </Select>}
      </section>
      <aside className="outfit-sidebar marketing-settings">
        <h2>{de ? "Vorlage" : "Template"}</h2>
        <div className="marketing-templates">
          {TEMPLATES.map(([d, e, patch]) => <button key={d} onClick={() => update(patch)} title={de ? d : e}>
            <i style={{ background: patch.from ? `radial-gradient(${patch.from}, ${patch.to})` : "repeating-conic-gradient(#999 0 25%, #ddd 0 50%) 0 0 / 12px 12px" }} />
            <span className="truncate">{de ? d : e}</span>
          </button>)}
        </div>
        {templates.map((s) => <div className="marketing-row" key={s.id}>
          <Button size="small" className="truncate" onClick={() => setScene({ ...BASE, ...s.scene })}>{s.name}</Button>
          <Button size="small" appearance="subtle" icon={<Dismiss16Regular />} aria-label={`${t("common.remove")} ${s.name}`}
            onClick={async () => { if (await ask(de ? "Vorlage löschen?" : "Delete template?", { kind: "warning" })) setTemplates(templates.filter((x) => x.id !== s.id)); }} />
        </div>)}
        <div className="marketing-row">
          <Input size="small" value={name} placeholder={de ? "Eigene Vorlage" : "Own template"} aria-label={de ? "Name der Vorlage" : "Template name"} onChange={(_, d) => setName(d.value)} />
          <Button size="small" disabled={!name.trim()} onClick={addTemplate}>{de ? "Speichern" : "Save"}</Button>
        </div>

        <h2>{de ? "Bild" : "Image"}</h2>
        <Field label={de ? "Ansichten" : "Views"}><Select value={scene.content} onChange={(_, d) => update({ content: d.value as Scene["content"] })}>
          <option value="front">{de ? "Vorne" : "Front"}</option>
          <option value="frontBack">{de ? "Vorne und hinten" : "Front and back"}</option>
          <option value="turn">{de ? "Vorne, Seite, hinten" : "Front, side, back"}</option>
          <option value="variants">{de ? "Alle Varianten" : "All variants"}</option>
        </Select></Field>
        <Field label="Format"><Select value={String(preset)} onChange={(_, d) => { const f = FORMATS[+d.value]; if (f) update({ width: f[1], height: f[2] }); }}>
          {preset < 0 && <option value="-1">{de ? "Eigene Größe" : "Custom size"}</option>}
          {FORMATS.map(([label, w, h], i) => <option key={label} value={i}>{label} · {w}×{h}</option>)}
        </Select></Field>
        <div className="marketing-row">{side("width", de ? "Breite" : "Width")}×{side("height", de ? "Höhe" : "Height")}</div>
        {small && <div role="alert">{de ? "Mindestens 256 × 256" : "At least 256 × 256"}</div>}
        <Field label={de ? "Hintergrund" : "Background"}><Select value={scene.background} onChange={(_, d) => update({ background: d.value as Scene["background"] })}>
          <option value="gradient">{de ? "Verlauf" : "Gradient"}</option>
          <option value="image">{de ? "Eigenes Bild" : "Own image"}</option>
          <option value="transparent">Transparent</option>
        </Select></Field>
        {scene.background === "gradient" && <div className="marketing-row">{colour("from", de ? "Mitte" : "Centre")}{colour("to", de ? "Rand" : "Edge")}</div>}
        {scene.background === "image" && <ImagePick label={de ? "Bild wählen" : "Choose image"} value={scene.image} change={(v) => update({ image: v })} />}
        {colour("text", de ? "Schriftfarbe" : "Text colour")}
        <Field label={`${de ? "Licht" : "Light"} ${scene.light} %`}><Slider size="small" min={30} max={200} value={scene.light} onChange={(_, d) => update({ light: d.value })} /></Field>
        <Checkbox label={de ? "Name anzeigen" : "Show name"} checked={scene.showTitle} onChange={(_, d) => update({ showTitle: d.checked === true })} />
        <Checkbox label={de ? "Schatten" : "Shadow"} checked={scene.shadow} disabled={scene.background === "transparent"} onChange={(_, d) => update({ shadow: d.checked === true })} />

        <h2>Branding</h2>
        <div className="marketing-row">
          <Select value={brand ? brandId : ""} aria-label={de ? "Branding-Profil" : "Brand profile"} onChange={(_, d) => setBrand(d.value)}>
            <option value="">{de ? "Ohne Branding" : "No branding"}</option>
            {brands.map((b) => <option key={b.id} value={b.id}>{b.name || "–"}</option>)}
          </Select>
          <Button size="small" onClick={() => {
            const id = crypto.randomUUID();
            setBrands([...brands, { id, name: de ? "Neues Profil" : "New profile", line: "", font: "Segoe UI", accent: "#4cc2ff" }]);
            setBrand(id);
          }}>{de ? "Neu" : "New"}</Button>
        </div>
        {brand && <>
          <Field label={de ? "Markenname" : "Brand name"}><Input size="small" value={brand.name} onChange={(_, d) => editBrand({ name: d.value })} /></Field>
          <ImagePick label="Logo" value={brand.logo} change={(logo) => editBrand({ logo })} />
          <Field label={de ? "Website, Discord oder Wasserzeichen" : "Website, Discord or watermark"}><Input size="small" value={brand.line} onChange={(_, d) => editBrand({ line: d.value })} /></Field>
          <Field label={de ? "Schrift" : "Font"}><Select value={brand.font} onChange={(_, d) => editBrand({ font: d.value })}>{FONTS.map((f) => <option key={f}>{f}</option>)}</Select></Field>
          <label className="marketing-row"><input type="color" value={brand.accent} onChange={(e) => editBrand({ accent: e.target.value })} />{de ? "Markenfarbe" : "Brand colour"}</label>
          <Button size="small" onClick={async () => { if (await ask(de ? "Branding-Profil löschen?" : "Delete brand profile?", { kind: "warning" })) { setBrands(brands.filter((b) => b.id !== brandId)); setBrand(""); } }}>{de ? "Profil löschen" : "Delete profile"}</Button>
        </>}

        <h2>Export</h2>
        <Field label={de ? "Dateityp" : "File type"}><Select value={type} onChange={(_, d) => setType(d.value as FileType)}>
          <option value="png">PNG</option><option value="webp">WebP</option>
          <option value="jpeg" disabled={scene.background === "transparent"}>JPEG</option>
        </Select></Field>
        <Checkbox label={de ? "Ein Bild pro Variante" : "One image per variant"} checked={each && scene.content !== "variants"} disabled={scene.content === "variants"} onChange={(_, d) => setEach(d.checked === true)} />
        <Checkbox label={de ? "STAR-Signatur" : "STAR signature"} checked={scene.signature} onChange={(_, d) => update({ signature: d.checked === true })} />
      </aside>
    </div>
  </div>;
}
