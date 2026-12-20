import { Button, Input, Select, Checkbox, Spinner } from "@fluentui/react-components";
import { invoke } from "@tauri-apps/api/core";
import { ask, save } from "@tauri-apps/plugin-dialog";
import { useState, useEffect, useRef, lazy, Suspense } from "react";
import { api, errorMessage, ItemDetail, ItemRow, itemName } from "../api";
import { useApp } from "../state";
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
    <div className="page stack" style={{ height: "100%", overflow: "auto" }}>
      <h1>Outfit Studio</h1>
      <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
        <Select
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
        <Input placeholder="Name" value={name} onChange={(_, d) => setName(d.value)} />
        <Button appearance="primary" disabled={blocked} onClick={() => write("save")}>
          {de ? "Speichern" : "Save"}
        </Button>
        <Button disabled={blocked} onClick={() => write("copy")}>
          {de ? "Duplizieren" : "Duplicate"}
        </Button>
        <Button disabled={blocked} onClick={exportJson}>
          JSON
        </Button>
        <Button disabled={busy || !active} onClick={() => write("delete")}>
          {de ? "Löschen" : "Delete"}
        </Button>
        <Button disabled={busy} onClick={() => load()}>
          {de ? "Neu" : "New"}
        </Button>
      </div>
      {missing.length > 0 && (
        <div role="alert">
          {de ? "Fehlt oder geändert. Bitte neu zuordnen" : "Missing or changed. Reassign"} —{" "}
          {missing.map((x) => x.slot + " " + x.drawable).join(", ")}
        </div>
      )}
      <div
        style={{
          display: "grid",
          gridTemplateColumns: "minmax(210px,26%) minmax(340px,1fr) minmax(180px,23%)",
          gap: 12,
          flex: 1,
          minHeight: 420,
        }}
      >
        <div className="stack" style={{ minHeight: 0 }}>
          <Input
            placeholder={de ? "Kategorie, Name, Resource" : "Slot, name, resource"}
            value={q}
            onChange={(_, d) => {
              setQ(d.value);
              setOffset(0);
            }}
          />
          <div style={{ overflowY: "auto", flex: 1 }}>
            {rows.map((i) => (
              <Button
                key={i.id}
                style={{ width: "100%", justifyContent: "start", textAlign: "left" }}
                appearance="subtle"
                disabled={busy || !i.gender || !i.hasModel}
                onClick={() => add(i.id)}
              >
                <div>
                  {i.gender === "male" ? "♂" : "♀"} {i.label || itemName(i)}
                  <div className="muted">
                    {i.sourceName} · {i.collection}
                  </div>
                </div>
              </Button>
            ))}
          </div>
          <div>
            <Button disabled={!offset} onClick={() => setOffset(offset - 40)}>
              ‹
            </Button>{" "}
            {Math.min(offset + 1, total)}–{Math.min(offset + 40, total)} / {total}{" "}
            <Button disabled={offset + 40 >= total} onClick={() => setOffset(offset + 40)}>
              ›
            </Button>
          </div>
        </div>
        <Suspense fallback={<Spinner />}>
          <Scene parts={parts} />
        </Suspense>
        <div style={{ overflowY: "auto" }}>
          <b>
            {de ? "Kombination" : "Combination"} · {parts.length}
          </b>
          {parts.map(({ detail, variantId, hidden }, i) => {
            const update = (patch: Partial<Part>) =>
              setParts((prev) => prev.map((p, j) => (j === i ? { ...p, ...patch } : p)));
            return (
              <div key={detail.item.id} style={{ marginTop: 12 }}>
                <Checkbox
                  label={itemName(detail.item)}
                  checked={!hidden}
                  onChange={() => update({ hidden: !hidden })}
                />
                <div className="muted">{detail.item.collection}</div>
                {!!detail.variations.length && (
                  <Select
                    style={{ maxWidth: "100%" }}
                    value={String(variantId)}
                    onChange={(_, d) => update({ variantId: Number(d.value) })}
                  >
                    {detail.variations.map(({ file }) => (
                      <option key={file.id} value={file.id}>
                        {file.textureLetter} · {file.race}
                      </option>
                    ))}
                  </Select>
                )}
                <Button
                  size="small"
                  appearance="subtle"
                  onClick={() => setParts(parts.filter((_, j) => j !== i))}
                >
                  {de ? "Entfernen" : "Remove"}
                </Button>
              </div>
            );
          })}
          <p className="muted">
            {de
              ? "Sichtbarkeit gilt nur für die Vorschau. Posen sind prozedural. Clipping nur in Grundpose. Keine Prop-Verankerung."
              : "Visibility affects preview only. Procedural poses. Bind pose clipping only. No prop anchors."}
          </p>
        </div>
      </div>
    </div>
  );
}
