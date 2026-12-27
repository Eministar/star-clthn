import { Add20Regular, Checkmark20Regular, ClothesHanger24Regular, Delete20Regular, MoreHorizontal20Regular, ChevronLeft20Regular, ChevronRight20Regular } from "@fluentui/react-icons";
import { useVisible } from "../components/ClothingPreview";
import { usePreviewRequest } from "../components/previewRequests";
import { Button, Input, Select, Checkbox, Spinner, Menu, MenuTrigger, MenuPopover, MenuList, MenuItem } from "@fluentui/react-components";
import { invoke } from "@tauri-apps/api/core";
import { ask } from "@tauri-apps/plugin-dialog";
import { save } from "../api";
import { useState, useEffect, useRef, lazy, Suspense } from "react";
import { api, errorMessage, ItemDetail, ItemRow, itemName } from "../api";
import { useApp } from "../state";
import { GameTestButton } from "../components/GameTest";
import { useI18n } from "../i18n";

const Scene = lazy(() => import("../components/OutfitScene"));
export type Part = { detail: ItemDetail; variantId?: number; hidden?: boolean };
type Pick = { itemId: number; variantId?: number };
type Saved = {
  id: string;
  revision: number;
  document: { name: string; parts: { slot: string; drawable: number }[] };
  picks: (Pick | null)[];
};

export function Thumbnail({ item }: {item: ItemRow}) {
  const app = useApp();
  const { ref, visible } = useVisible<HTMLSpanElement>();
  const result = usePreviewRequest(visible ? JSON.stringify([app.project?.id, app.dataVersion, item.id, "auto"]) : null,
    () => api.clothingThumbnail(item.id, "auto"), true);
  return <span ref={ref} className="outfit-thumb" aria-hidden>
    {result?.value ? <img src={result.value.url} alt="" /> : <ClothesHanger24Regular />}
  </span>;
}

export function OutfitPage() {
  const app = useApp();
  const { lang } = useI18n();
  if (!app.project)
    return (
      <div className="page">
        {lang === "de" ? "Bitte zuerst ein Projekt öffnen." : "Open a project first."}
      </div>
    );
  return <Editor key={app.project.id + ":" + app.dataVersion} project={app.project.id} />;
}

function Editor({ project }: { project: string }) {
  const app = useApp();
  const { lang } = useI18n();
  const de = lang === "de";
  const [parts, setParts] = useState<Part[]>([]);
  const [name, setName] = useState("");
  const [saved, setSaved] = useState<Saved[]>([]);
  const [active, setActive] = useState<Saved>();
  const [q, setQ] = useState("");
  const [offset, setOffset] = useState(0);
  const [rows, setRows] = useState<ItemRow[]>([]);
  const [total, setTotal] = useState(0);
  const [busy, setBusy] = useState(false);
  const report = (e: unknown) => app.notify("error", errorMessage(e));
  const refresh = async () => setSaved(await invoke<Saved[]>("list_outfits"));
  const gender = parts[0]?.detail.item.gender ?? undefined;
  const picks = parts.map((p) => ({ itemId: p.detail.item.id, variantId: p.variantId }));
  const run = async (action: () => Promise<void>) => {
    setBusy(true);
    try {
      await action();
    } catch (e) {
      report(e);
    } finally {
      setBusy(false);
    }
  };
  const add = (id: number) =>
    run(async () => {
      const detail = await api.getItem(id);
      if (!detail.item.gender || detail.drawables.length !== 1 || (gender && detail.item.gender !== gender))
        throw Error(de ? "Keine eindeutige Zuordnung" : "Ambiguous assignment");
      setParts((prev) => [
        ...prev.filter((p) => p.detail.item.slotCode !== detail.item.slotCode),
        { detail, variantId: detail.variations[0]?.file.id },
      ]);
    });
  const initial = useRef(app.pageParams.itemId);
  useEffect(() => {
    void refresh().catch(report);
    if (initial.current) void add(initial.current);
  }, []);
  useEffect(() => {
    let live = true;
    const timer = setTimeout(
      () =>
        api
          .listItems({ search: q || undefined, gender }, offset, 40)
          .then((p) => {
            if (live) {
              setRows(p.rows);
              setTotal(p.total);
            }
          })
          .catch(report),
      180,
    );
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [q, gender, offset]);
  useEffect(() => setOffset(0), [gender]);
  const load = (o?: Saved) =>
    run(async () => {
      const next: Part[] = [];
      if (o)
        for (const p of o.picks)
          if (p) next.push({ detail: await api.getItem(p.itemId), variantId: p.variantId });
      setActive(o);
      setName(o?.document.name ?? "");
      setParts(next);
    });
  const write = (mode: "save" | "copy" | "delete") =>
    run(async () => {
      const current = mode === "copy" ? undefined : active;
      if (
        mode === "delete" &&
        !(await ask(de ? "Gespeichertes Outfit löschen?" : "Delete saved outfit?", { kind: "warning" }))
      )
        return;
      const id = await invoke<string>("write_outfit", {
        project,
        id: current?.id ?? null,
        revision: current?.revision ?? 0,
        name: mode === "delete" ? null : mode === "copy" ? name + (de ? " Kopie" : " copy") : name,
        picks,
      });
      const list = await invoke<Saved[]>("list_outfits");
      setSaved(list);
      const found = list.find((o) => o.id === id);
      setActive(found);
      setName(found?.document.name ?? "");
      if (!found) setParts([]);
    });
  const exportJson = () =>
    run(async () => {
      const path = await save({
        defaultPath: "outfit.json",
        filters: [{ name: "JSON", extensions: ["json"] }],
      });
      if (path) await invoke("export_outfit", { path, name, picks });
    });
  const missing =
    active?.document.parts.filter(
      (s, i) => !active.picks[i] && !parts.some((p) => p.detail.item.slotCode === s.slot),
    ) ?? [];
  const blocked = busy || !name.trim() || !parts.length || !!missing.length;
  return (
    <div className="page stack outfit-page">
      <header className="outfit-actions">
        <h1 className="page-title">Outfit Studio</h1>
        <Select
          aria-label={de ? "Gespeichertes Outfit" : "Saved outfit"}
          disabled={busy}
          value={active?.id ?? ""}
          onChange={(_, d) => load(saved.find((x) => x.id === d.value))}
        >
          <option value="">{de ? "Neues Outfit" : "New outfit"}</option>
          {saved.map((o) => (
            <option key={o.id} value={o.id}>
              {o.picks.includes(null) ? "⚠ " : ""}
              {o.document.name}
            </option>
          ))}
        </Select>
        <Input className="outfit-name" aria-label={de ? "Outfitname" : "Outfit name"} placeholder="Name" value={name} onChange={(_, d) => setName(d.value)} />
        <Button appearance="primary" disabled={blocked} onClick={() => write("save")}>
          {de ? "Speichern" : "Save"}
        </Button>
        <Button icon={<Add20Regular />} disabled={busy} onClick={() => load()}>
          {de ? "Neu" : "New"}
        </Button>
        <GameTestButton picks={picks} />
        <Menu>
          <MenuTrigger disableButtonEnhancement>
            <Button icon={<MoreHorizontal20Regular />} aria-label={de ? "Weitere Aktionen" : "More actions"} />
          </MenuTrigger>
          <MenuPopover><MenuList>
            <MenuItem disabled={blocked} onClick={() => write("copy")}>{de ? "Duplizieren" : "Duplicate"}</MenuItem>
            <MenuItem disabled={blocked} onClick={exportJson}>{de ? "JSON exportieren" : "Export JSON"}</MenuItem>
            <MenuItem disabled={busy || !active} onClick={() => write("delete")}>{de ? "Löschen" : "Delete"}</MenuItem>
          </MenuList></MenuPopover>
        </Menu>
      </header>
      {missing.length > 0 && (
        <div role="alert">
          {de ? "Fehlt oder geändert. Bitte neu zuordnen" : "Missing or changed. Reassign"} —{" "}
          {missing.map((x) => x.slot + " " + x.drawable).join(", ")}
        </div>
      )}
      <div className="outfit-workspace">
        <aside className="outfit-sidebar">
          <h2>{de ? "Katalog" : "Catalog"} <span>{total}</span></h2>
          <Input
            aria-label={de ? "Katalog durchsuchen" : "Search catalog"}
            placeholder={de ? "Slot, Name, Resource" : "Slot, name, resource"}
            value={q}
            onChange={(_, d) => { setQ(d.value); setOffset(0); }}
          />
          <div className="outfit-list" key={offset + "/" + q}>
            {rows.map(item => {
              const selected = parts.some(p => p.detail.item.id === item.id);
              const replaces = parts.find(p => p.detail.item.slotCode === item.slotCode);
              const sub = [item.sourceName, item.collection?.replace(/^mp_[mf]_/, "")].filter(Boolean);
              const hint = !selected && replaces
                ? (de ? "Ersetzt " : "Replaces ") + itemName(replaces.detail.item)
                : item.collection;
              return <button key={item.id} className="outfit-choice" aria-pressed={selected}
                disabled={busy || !item.gender || !item.hasModel}
                title={[itemName(item), hint].filter(Boolean).join(" · ")}
                onClick={() => { if (!selected) void add(item.id); }}>
                <Thumbnail item={item} />
                <span className="outfit-caption">
                  <strong>{item.label || itemName(item)}</strong>
                  <small>{item.gender === "male" ? "♂" : item.gender === "female" ? "♀" : ""} {[...new Set(sub)].join(" · ")}</small>
                </span>
                {selected ? <Checkmark20Regular /> : <Add20Regular />}
              </button>;
            })}
            {!rows.length && <p className="muted">{de ? "Keine Treffer" : "No results"}</p>}
          </div>
          <div className="outfit-pager">
            <Button size="small" icon={<ChevronLeft20Regular />} aria-label={de ? "Zurück" : "Previous"}
              disabled={!offset} onClick={() => setOffset(offset - 40)} />
            <span>{Math.min(offset + 1, total)}–{Math.min(offset + 40, total)} / {total}</span>
            <Button size="small" icon={<ChevronRight20Regular />} aria-label={de ? "Weiter" : "Next"}
              disabled={offset + 40 >= total} onClick={() => setOffset(offset + 40)} />
          </div>
        </aside>
        <Suspense fallback={<Spinner />}>
          <Scene parts={parts} />
        </Suspense>
        <aside className="outfit-sidebar outfit-parts">
          <h2>{de ? "Im Outfit" : "In outfit"} <span>{parts.length}</span></h2>
          <div className="outfit-list">
            {!parts.length && <p className="muted">{de ? "Wähle links ein Teil aus. Pro Slot kannst du ein Modell tragen." : "Choose an item from the catalog. Each slot holds one model."}</p>}
            {parts.map(({ detail, variantId, hidden }, i) => {
              const update = (patch: Partial<Part>) =>
                setParts(prev => prev.map((p, j) => j === i ? { ...p, ...patch } : p));
              const label = itemName(detail.item);
              return <section className="outfit-part" key={detail.item.id}>
                <div className="outfit-part-head">
                  <Checkbox label={label} checked={!hidden} onChange={() => update({ hidden: !hidden })} />
                  <Button size="small" appearance="subtle" icon={<Delete20Regular />}
                    aria-label={(de ? "Entfernen" : "Remove") + " " + label}
                    title={de ? "Aus Outfit entfernen" : "Remove from outfit"}
                    onClick={() => setParts(parts.filter((_, j) => j !== i))} />
                </div>
                <small className="truncate muted" title={detail.item.collection ?? undefined}>{detail.item.collection}</small>
                {!!detail.variations.length && <Select
                  aria-label={(de ? "Variante " : "Variant ") + label}
                  value={String(variantId)} onChange={(_, d) => update({ variantId: Number(d.value) })}>
                  {detail.variations.map(({ file }) => (
                    <option key={file.id} value={file.id}>
                      {de ? "Variante" : "Variant"} {file.textureLetter?.toUpperCase()} · {file.race}
                    </option>
                  ))}
                </Select>}
              </section>;
            })}
          </div>
          <details className="outfit-help">
            <summary>{de ? "Hinweise zur Vorschau" : "Preview notes"}</summary>
            <p>{de ? "Die Häkchen steuern nur die Vorschau. Posen sind prozedural. Clipping nur in Grundpose. Keine Prop-Verankerung."
              : "Visibility affects preview only. Procedural poses. Bind pose clipping only. No prop anchors."}</p>
          </details>
        </aside>
      </div>
    </div>
  );
}
