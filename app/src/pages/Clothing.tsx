import { invoke } from "@tauri-apps/api/core";
import { open as pickFile } from "@tauri-apps/plugin-dialog";
import { YmtCompare } from "../components/YmtCompare";
import {Resources,type Path} from "../components/Resources";
import {Organization} from "../components/Organization";
import { MouseEvent, useEffect, useMemo, useRef, useState } from "react";
import {
  Accordion,
  AccordionHeader,
  AccordionItem,
  AccordionPanel,
  Badge,
  Button,
  Dropdown,
  Field,
  Input,
  Option,
  SearchBox,
  Select,
  Popover,
  PopoverSurface,
  PopoverTrigger,
  Spinner,
  Switch,
  tokens,
} from "@fluentui/react-components";
import { ArrowLeft20Regular, Filter20Regular, PanelLeft20Regular, Settings20Regular, Cube20Regular, FolderOpen20Regular, Image20Regular } from "@fluentui/react-icons";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { api, errorMessage, FileRow, formatBytes, IssueRow, ItemDetail, ItemFilter, ItemRow, itemName, ThumbnailMode } from "../api";
import { issueHint, issueTitle, useI18n } from "../i18n";
import { useApp } from "../state";
import { NoProject, PageTitle, SeverityIcon } from "../components/common";
import { usePagedRows, VirtualList } from "../components/VirtualList";
import { showNativeMenu } from "../components/contextMenu";
import { VariantEditor } from "./Variants";
import { ClothingPreview } from "../components/ClothingPreview";
import { ClothingGallery } from "../components/ClothingGallery";
import { usePreviewRequest } from "../components/previewRequests";

const COMPONENT_SLOTS = ["head", "berd", "hair", "uppr", "lowr", "hand", "feet", "teef", "accs", "task", "decl", "jbib"];
const PROP_SLOTS = ["p_head", "p_eyes", "p_ears", "p_mouth", "p_lhand", "p_rhand", "p_lwrist", "p_rwrist", "p_hip", "p_lfoot", "p_rfoot", "ph_lhand", "ph_rhand"];
const COLS = "var(--clothing-columns)";
/** "mp_f_neroclothing_6" → "neroclothing_6" (the ped is shown separately). */
const shortCollection = (c: string | null) => (c ? c.replace(/^mp_[mf]_/i, "") : "–");

function useDebounced<T>(v: T, ms: number): T {
  const [d, setD] = useState(v);
  useEffect(() => {
    const h = setTimeout(() => setD(v), ms);
    return () => clearTimeout(h);
  }, [v, ms]);
  return d;
}

export function ClothingPage({ previews = false }: { previews?: boolean }) {
  const { t, lang } = useI18n();
  const de = lang === "de";
  const [size, setSize] = useState(() => Math.max(128, Math.min(300, Number(localStorage.getItem("gallerySize")) || 148)));
  const app = useApp();
  const searchInput = useRef<HTMLInputElement>(null);
  const [search, setSearch] = useState<string>(app.pageParams.search??"");
  useEffect(()=>{setSelected(app.pageParams.itemId??null);setSearch(app.pageParams.search??"")},[app.pageParams]);
  const [gender, setGender] = useState<string | undefined>();
  const [kind, setKind] = useState<string | undefined>();
  const [slot, setSlot] = useState<string | undefined>();
  const [withIssues, setWithIssues] = useState(false);
  const [selected, setSelected] = useState<number | null>(app.pageParams.itemId ?? null);
  const [focus, setFocus] = useState(0);
  const [layout, setLayout] = useState(previews ? "gallery" : "compact");
  const [widePreview, setWidePreview] = useState(false);
  const closePreview = () => {
    setSelected(null);
    setWidePreview(false);
    if (layout !== "gallery") searchInput.current?.focus({ preventScroll: true });
  };
  useEffect(() => {
    if (selected === null) return;
    const escape = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || event.defaultPrevented || event.isComposing || event.repeat ||
          document.fullscreenElement || document.querySelector('[role="dialog"], [role="menu"], [role="listbox"]')) return;
      if (event.target instanceof Element && event.target.closest('input, textarea, select, [contenteditable="true"]')) return;
      event.preventDefault();
      closePreview();
    };
    document.addEventListener("keydown", escape);
    return () => document.removeEventListener("keydown", escape);
  }, [selected, layout]);
  const [thumbMode, setThumbMode] = useState<ThumbnailMode>("auto");
  const [clearing, setClearing] = useState(false);
  const q = useDebounced(search, 200);

  const [path,setPath]=useState<Path>();
  const [order,sort]=useState("");
  function pick(p?:Path){
    setPath(p);setSelected(null);setGender(p?.group?.gender);setKind(p?.group?.kind);setSlot(p?.group?.slotCode);setWidePreview(false);
  }
  useEffect(()=>{setPath(undefined);setKind(undefined);setGender(undefined);setSlot(undefined);setWithIssues(false)},[app.project?.id,app.pageParams]);
  const filter: ItemFilter = useMemo(
    () => ({ search: q || undefined, gender, kind, slotCode: slot, withIssues, sourceId:path?.source.id,collection:path?.collection,order }),
    [q, gender, kind, slot, withIssues,path,order],
  );
  const [batch,choose]=useState<number[]>([]);
  useEffect(()=>choose([]),[filter,app.dataVersion,app.project?.id,layout]);
  const rows = usePagedRows<ItemRow>((o, l) => api.listItems(filter, o, l), [filter, app.dataVersion, app.project?.id]);

  if (!app.project) return <div className="page"><NoProject /></div>;

  const genderLabel = (g: string | null) => (g === "male" ? t("common.male") : g === "female" ? t("common.female") : t("common.unknown"));
  const slots = kind === "prop" ? PROP_SLOTS : kind === "component" ? COMPONENT_SLOTS : [...COMPONENT_SLOTS, ...PROP_SLOTS];
  const open = (id: number) => { setSelected(id); setFocus((n) => n + 1); };
  const project = app.project.id;
  const toggle = (id: number) => choose(list => list.includes(id) ? list.filter(x => x !== id) : list.length < 500 ? [...list, id] : list);
  const generate = async (save: boolean, variants: boolean) => {
    try {
      const out = save ? await pickFile({ directory: true }) : null;
      if (save && !out) return;
      await invoke("batch_thumbnails", { project, ids: batch, mode: thumbMode, variants, out });
    } catch (e) { app.notify("error", errorMessage(e)); }
  };
  const contextMenu = async (e: MouseEvent, id: number) => {
    e.preventDefault();
    setSelected(id);
    try {
      const d = await api.getItem(id);
      const first = d.drawables[0] ?? d.variations[0]?.file;
      const { revision } = await invoke<{ revision: string }>("get_annotation", { id });
      const cover = async (clear: boolean) => {
        try {
          const file = clear ? null : await pickFile({ filters: [{name:"PNG / JPEG", extensions:["jpg","jpeg","png"]}] });
          if (!clear && !file) return;
          await invoke("set_cover", { project, id, revision, file, clear });
          setThumbMode("auto");
          app.bumpData();
        } catch (e) { app.notify("error", errorMessage(e)); }
      };
      const variant = d.variations[0]?.file;
      await showNativeMenu([
        { text: de ? "Auswahl umschalten (Strg+Klick)" : "Toggle selection (Ctrl+click)", action: () => toggle(id) },
        { text: de ? "Titelbild wählen…" : "Choose cover…", action: () => cover(false) },
        { text: de ? "Titelbild entfernen" : "Remove cover", action: () => cover(true) },
        ...(variant ? [{ text: t("nav.studio"), action: () => app.navigate("studio", { path: variant.absPath, returnItem: id, returnVariant: variant.id, returnPage: app.page }) }] : []),
        { text: t("preview.open"), action: () => open(id) },
        { text: t("preview.window"), action: () => api.openClothingPreview(id) },
        ...(first ? [
          { text: t("common.showInExplorer"), action: () => revealItemInDir(first.absPath) },
          { text: t("common.copyPath"), action: () => navigator.clipboard.writeText(first.absPath) },
        ] : []),
      ]);
    } catch (e) { app.notify("error", errorMessage(e)); }
  };
  const regenerate = async () => {
    setClearing(true);
    try {
      await api.regenerateThumbnails();
    } catch (e) { app.notify("error", errorMessage(e)); }
    finally { setClearing(false); }
  };

  return (
    <div className="page fill clothing-page">
      <PageTitle>{t(previews ? "nav.preview" : "clothing.title")}</PageTitle>
      <div className="toolbar clothing-toolbar">
        <Resources pick={pick}/>
        <YmtCompare />
        <SearchBox
          placeholder={t("clothing.searchPlaceholder")}
          value={search}
          onChange={(_, d) => setSearch(d.value)}
          className="clothing-search"
          ref={searchInput}
        />
        {batch.length>0&&<><Organization ids={batch}/>
          <Popover><PopoverTrigger disableButtonEnhancement><Button>PNG</Button></PopoverTrigger>
            <PopoverSurface className="clothing-popover">
              <Button onClick={() => generate(false,false)}>{de ? "Vorschauen vorbereiten" : "Cache previews"}</Button>
              <Button onClick={() => generate(true,false)}>{de ? "Auswahl exportieren…" : "Export selection…"}</Button>
              <Button onClick={() => generate(true,true)}>{de ? "Alle Varianten exportieren…" : "Export all variants…"}</Button>
            </PopoverSurface>
          </Popover><Button onClick={()=>choose([])}>× {batch.length}</Button></>}
        <Popover positioning="below-start">
          <PopoverTrigger disableButtonEnhancement>
            <Button icon={<Filter20Regular />} appearance={gender || kind || slot || withIssues ? "primary" : "secondary"}>{t("textures.problem")}</Button>
          </PopoverTrigger>
          <PopoverSurface className="clothing-popover">
            <Dropdown
              placeholder={t("clothing.gender")}
              value={gender ? genderLabel(gender) : `${t("clothing.gender")} · ${t("common.all")}`}
              selectedOptions={[gender ?? ""]}
              onOptionSelect={(_, d) => setGender(d.optionValue || undefined)}
              style={{ minWidth: 130 }}
              aria-label={t("clothing.gender")}
            >
              <Option value="">{t("common.all")}</Option>
              <Option value="male">{t("common.male")}</Option>
              <Option value="female">{t("common.female")}</Option>
              <Option value="unknown">{t("common.unknown")}</Option>
            </Dropdown>
            <Dropdown
              value={kind === "component" ? t("common.component") : kind === "prop" ? t("common.prop") : `${t("clothing.type")} · ${t("common.all")}`}
              selectedOptions={[kind ?? ""]}
              onOptionSelect={(_, d) => {
                setKind(d.optionValue || undefined);
                setSlot(undefined);
              }}
              style={{ minWidth: 130 }}
              aria-label={t("clothing.type")}
            >
              <Option value="">{t("common.all")}</Option>
              <Option value="component">{t("common.component")}</Option>
              <Option value="prop">{t("common.prop")}</Option>
            </Dropdown>
            <Dropdown
              value={slot ?? `${t("clothing.slot")}: ${t("common.all")}`}
              selectedOptions={[slot ?? ""]}
              onOptionSelect={(_, d) => setSlot(d.optionValue || undefined)}
              style={{ minWidth: 130 }}
              aria-label={t("clothing.slot")}
            >
              <Option value="">{t("common.all")}</Option>
              {slots.map((s) => (
                <Option key={s} value={s}>
                  {s}
                </Option>
              ))}
            </Dropdown>
            <Select aria-label="Sort" value={order} onChange={(_,d)=>sort(d.value)}>
             <option value="">{t("clothing.slot")}</option><option value="name">{t("clothing.label")}</option>
             <option value="textures">{t("clothing.textures")} ↓</option><option value="index">ID ↑</option>
            </Select>
            <Switch label={t("clothing.onlyIssues")} checked={withIssues} onChange={(_, d) => setWithIssues(d.checked)} />
          </PopoverSurface>
        </Popover>
        <Select value={layout} aria-label={t("preview.listMode")} onChange={(e) => setLayout(e.target.value)}>
          <option value="compact">{t("preview.compact")}</option>
          <option value="detail">{t("preview.detail")}</option>
          <option value="gallery">{t("preview.gallery")}</option>
        </Select>
        {layout === "gallery" && <Popover positioning="below-end">
          <PopoverTrigger disableButtonEnhancement>
            <Button icon={<Settings20Regular />} aria-label={t("preview.gallerySettings")} title={t("preview.gallerySettings")} />
          </PopoverTrigger>
          <PopoverSurface className="clothing-popover">
            <Field label={(de ? "Kachelgröße" : "Tile size") + " · " + size + " px"}>
              <input type="range" min={128} max={300} step={4} value={size} onChange={e => {setSize(+e.target.value);localStorage.setItem("gallerySize",e.target.value)}} />
            </Field>
            <Field label={t("preview.thumbMode")}><Select aria-label={t("preview.thumbMode")} value={thumbMode} onChange={(e) => setThumbMode(e.target.value as ThumbnailMode)}>
              <option value="auto">{t("preview.auto")}</option>
              <option value="model">{t("preview.model")}</option>
              <option value="texture">{t("preview.texture")}</option>
            </Select></Field>
            <div className="preview-cache-limit">
              <span>{t("preview.cache")}</span>
              <Select aria-label={t("preview.cache")} value={app.settings?.thumbnailCacheMib ?? 128} disabled={!app.settings}
                onChange={(e) => app.settings && void app.setSettings({ ...app.settings, thumbnailCacheMib: Number(e.target.value) })}>
                {[0, 32, 64, 128, 256, 512].map((mib) => <option key={mib} value={mib}>{mib}</option>)}
              </Select>
            </div>
            <Button size="small" disabled={clearing} onClick={() => void regenerate()}>{t("preview.regenerate")}</Button>
          </PopoverSurface>
        </Popover>}
        <span className="muted clothing-result-count">
          {rows.total !== null && t("common.results", { n: rows.total.toLocaleString() })}
        </span>
      </div>
      {path&&<div style={{display:"flex",gap:4,alignItems:"center",flexWrap:"wrap"}}>
        <Button size="small" appearance="subtle" onClick={()=>pick()}>{app.project.name}</Button> ›
        <Button size="small" onClick={()=>pick({source:path.source})}>{path.source.resourceName}</Button>
        {path.collection!==undefined&&<>› <Button size="small" onClick={()=>pick({source:path.source,collection:path.collection})}>{path.collection||"–"}</Button></>}
        {[gender,kind,slot].filter(Boolean).map((text,i)=><span key={i}>› {text}</span>)}
        <Button size="small" onClick={()=>pick()}>×</Button></div>}
      <div className={"split clothing-split" + (selected !== null ? " has-preview" : "") + (widePreview ? " wide-preview" : "") + (previews ? " preview-page-split" : "") + (layout === "gallery" ? " gallery-split" : "")}>
        <div className="master">
          {layout !== "gallery" && <div className="list-header" style={{ gridTemplateColumns: COLS }}>
            <span />
            <span>{t("clothing.slot")}</span>
            <span>{t("clothing.label")}</span>
            <span>{t("clothing.collection")}</span>
            <span>{t("clothing.gender")}</span>
            <span style={{ textAlign: "right" }} title={t("clothing.textures")}>
              {t("clothing.variantsShort")}
            </span>
          </div>}
          {rows.total === null ? (
            <div className="empty">
              <Spinner size="small" />
            </div>
          ) : rows.total === 0 ? (
            <div className="empty">{app.project.items === 0 ? <>
              <strong>{app.project.name}</strong>
              <p>{t("clothing.emptyProject")}</p>
              <Button appearance="primary" onClick={() => app.pickAndImport(true)}>{t("home.importFolder")}</Button>
              <Button onClick={() => app.pickAndImport(false)}>{t("home.importFiles")}</Button>
            </> : t("clothing.empty")}</div>
          ) : layout === "gallery" ? (
            <ClothingGallery total={rows.total} get={rows.get} selected={selected}
              size={size} batch={batch} toggle={toggle} select={id => {choose([]); setSelected(id)}} open={open} contextMenu={contextMenu}
              mode={thumbMode} />
          ) : (
            <VirtualList
              key={layout}
              count={rows.total}
              get={rows.get}
              version={rows.version}
              rowHeight={layout === "detail" ? 57 : 40}
              render={(r) =>
                r ? (
                  <div
                    className={"list-row" + ((batch.includes(r.id)||selected === r.id) ? " selected" : "") + (layout === "detail" ? " clothing-detail-row" : "")}
                    style={{ gridTemplateColumns: COLS }}
                    role="button"
                    tabIndex={0}
                    aria-pressed={selected === r.id}
                    title="Ctrl + Click · Tags"
                    onClick={e => {if(e.ctrlKey)toggle(r.id);else {choose([]);setSelected(r.id)}}}
                    onDoubleClick={() => open(r.id)}
                    onKeyDown={(e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); open(r.id); } }}
                    onContextMenu={(e) => void contextMenu(e, r.id)}
                  >
                    <span style={{ display: "flex" }}>
                      {r.worstSeverity !== null ? (
                        <SeverityIcon severity={r.worstSeverity} />
                      ) : r.kind === "prop" ? (
                        <Image20Regular />
                      ) : (
                        <Cube20Regular />
                      )}
                    </span>
                    <span className="mono truncate" title={[itemName(r), r.collection, genderLabel(r.gender)].filter(Boolean).join(" · ")}>{itemName(r)}</span>
                    <span className={r.label ? "truncate" : "truncate empty-label"} data-collection={shortCollection(r.collection)} title={r.label ?? r.collection ?? undefined}>
                      {r.label ?? <span className="tertiary">–</span>}
                    </span>
                    <span className="truncate muted" title={r.collection ?? undefined}>
                      {shortCollection(r.collection)}
                    </span>
                    <span className="muted truncate">{genderLabel(r.gender)}</span>
                    <span style={{ textAlign: "right" }}>{r.textureCount}</span>
                    {layout === "detail" && <small className="truncate muted">{r.ped ?? t("common.unknown")} · {r.sourceName}</small>}
                  </div>
                ) : (
                  <div className="list-row" style={{ gridTemplateColumns: COLS }}>
                    <span />
                    <span className="tertiary">…</span>
                  </div>
                )
              }
            />
          )}
        </div>
        {(selected !== null || !previews) && <div className="detail">
          {selected === null ? <div className="empty">{t("clothing.select")}</div> : <>
            <div className="clothing-preview-navigation">
              <Button className="clothing-back" appearance="subtle" size="small" icon={<ArrowLeft20Regular />}
                onClick={closePreview} aria-keyshortcuts="Escape" title="Esc">
                {layout === "gallery" ? t("preview.backToGallery") : t("preview.backToList")}
              </Button>
              <Button className="clothing-toggle-list" appearance="subtle" size="small" icon={<PanelLeft20Regular />}
                aria-expanded={!widePreview} onClick={() => setWidePreview((value) => !value)}>
                {t(widePreview ? "preview.showList" : "preview.hideList")}
              </Button>
            </div>
            <ItemPanel key={app.project.id + "/" + selected} id={selected} focus={focus} />
          </>}
        </div>}
      </div>
    </div>
  );
}

function ItemPanel({ id, focus }: { id: number; focus: number }) {
  const app = useApp();
  const { t } = useI18n();
  const result = usePreviewRequest(JSON.stringify([app.project?.id, id, app.dataVersion]), () => api.getItem(id));
  const [last, setLast] = useState<ItemDetail>();
  const [variantsOpen, setVariantsOpen] = useState(false);
  useEffect(() => { if (result?.value) setLast(result.value); }, [result?.value]);
  const detail = result?.value ?? last;
  if (result?.error) return <div role="alert">{result.error}</div>;
  if (!detail) return <Spinner size="small" label={t("preview.modelLoading")} />;
  return <>
    <h2 className="clothing-name">{itemName(detail.item)}{detail.item.variant && <span className="muted">_{detail.item.variant}</span>}
      <Badge appearance="tint" shape="rounded">{detail.item.kind === "prop" ? t("common.prop") : t("common.component")}</Badge>
    </h2>
    <Organization key={app.project?.id+":"+detail.item.id+":"+app.dataVersion} ids={[detail.item.id]}/>
    <Button disabled={!detail.item.gender || detail.drawables.length!==1} onClick={()=>app.navigate("outfits",{itemId:detail.item.id})}>+ {t("nav.outfits")}</Button>
    <ClothingPreview detail={detail} focus={focus}
      initialVariant={app.pageParams.itemId === id ? app.pageParams.variantId : undefined}
      information={<ItemInformation d={detail} />}
      editVariants={detail.item.collection ? () => setVariantsOpen(true) : undefined} />
    {variantsOpen && <VariantEditor itemId={id} name={itemName(detail.item)} open onClose={() => setVariantsOpen(false)} />}
  </>;
}

function ItemInformation({ d }: { d: ItemDetail }) {
  const { t } = useI18n();
  const app = useApp();
  const [label, setLabel] = useState(d.item.label ?? "");
  const i = d.item;
  useEffect(() => { setLabel(i.label ?? ""); }, [i.label]);
  const saveLabel = async () => {
    if ((i.label ?? "") === label.trim()) return;
    try {
      await api.setItemLabel(i.id, label.trim() || null);
      app.bumpData();
    } catch (e) {
      app.notify("error", errorMessage(e));
    }
  };

  return (
    <div>
      <div className="muted" style={{ fontSize: 12, marginBottom: 12 }}>
        {i.ped || t("common.unknown")}
        {i.collection && ` · ${i.collection}`} · {i.sourceName}
      </div>

      <Field label={t("clothing.label")} style={{ marginBottom: 16 }}>
        <Input
          value={label}
          placeholder={t("clothing.labelPlaceholder")}
          onChange={(_, v) => setLabel(v.value)}
          onBlur={saveLabel}
          onKeyDown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()}
        />
      </Field>

      <div className="section-title" style={{ marginTop: 0 }}>
        {t("clothing.issues")}
      </div>
      {d.issues.length === 0 ? (
        <div className="muted" style={{ fontSize: 13 }}>
          {t("clothing.noIssues")}
        </div>
      ) : (
        <IssueGroups d={d} />
      )}

      <div className="section-title">{t("clothing.model")}</div>
      {d.drawables.length === 0 && <div className="muted" style={{ fontSize: 13 }}>{t("clothing.noModel")}</div>}
      {d.drawables.map((f) => (
        <FileCard key={f.id} f={f} />
      ))}
      {d.physics.length > 0 && (
        <>
          <div className="section-title">{t("clothing.physics")}</div>
          {d.physics.map((f) => (
            <FileCard key={f.id} f={f} />
          ))}
        </>
      )}

      <div className="section-title">{t("clothing.textures")} ({d.variations.length})</div>
      {d.variations.map((v) => {
        const tex = v.textures[0];
        return (
          <div key={v.file.id} className="card">
            <span className="letter-badge">
              {(v.file.textureLetter ?? "?").toUpperCase()}
            </span>
            <div className="card-text">
              <span className="truncate selectable">{v.file.fileName}</span>
              <span className="card-desc">
                {tex ? `${tex.width}×${tex.height} · ${tex.format} · ${tex.levels} Mips` : "–"}
                {v.file.race && ` · ${v.file.race}`} · {formatBytes(v.file.size)}
                {v.textures.length > 1 && ` · ${t("clothing.textureCount", { n: v.textures.length })}`}
              </span>
            </div>
            <FileMenuButton f={v.file} />
          </div>
        );
      })}

      <Accordion collapsible style={{ marginTop: 16 }} className="tech-accordion">
        <AccordionItem value="adv">
          <AccordionHeader>{t("clothing.advanced")}</AccordionHeader>
          <AccordionPanel>
            {[...d.drawables, ...d.physics, ...d.variations.map((v) => v.file)].map((f) => (
              <div key={f.id} className="tech-block">
                <div className="tech-title selectable" title={f.absPath}>
                  {f.fileName}
                </div>
                <div className="kv selectable">
                  <span>{t("textures.file")}</span>
                  <span className="mono wrap">{f.relPath}</span>
                  <span>{t("clothing.version")}</span>
                  <span>{f.rscVersion ?? "–"}</span>
                  <span>{t("clothing.inStream")}</span>
                  <span>{f.inStream ? t("common.yes") : t("common.no")}</span>
                  <span>{t("clothing.canonical")}</span>
                  <span className="mono wrap">{f.canonicalName ?? "–"}</span>
                  <span>{t("clothing.hash")}</span>
                  <span className="mono" title={f.hash ?? undefined}>
                    {f.hash ? `${f.hash.slice(0, 16)}…` : "–"}
                  </span>
                </div>
              </div>
            ))}
          </AccordionPanel>
        </AccordionItem>
      </Accordion>
    </div>
  );
}

/** Issues of one item grouped by code: one card per problem type with the affected files. */
function IssueGroups({ d }: { d: ItemDetail }) {
  const { t, lang } = useI18n();
  const files = new Map<number, FileRow>();
  [...d.drawables, ...d.physics, ...d.variations.map((v) => v.file)].forEach((f) => files.set(f.id, f));
  const groups = new Map<string, IssueRow[]>();
  for (const x of d.issues) groups.set(x.code, [...(groups.get(x.code) ?? []), x]);
  const sorted = [...groups.values()].sort((a, b) => a[0].severity - b[0].severity);
  return (
    <>
      {sorted.map((g) => {
        const x = g[0];
        const names = g.flatMap((i) => (i.fileIds.length ? i.fileIds.map((id) => files.get(id)?.fileName ?? null) : [null]));
        const shown = [...new Set(names.filter((n): n is string => !!n))];
        return (
          <div key={x.code} className="card issue-card">
            <SeverityIcon severity={x.severity} />
            <div className="card-text" style={{ gap: 4 }}>
              <span className="issue-head">
                <b>{issueTitle(lang, x.code)}</b>
                {g.length > 1 && (
                  <Badge appearance="tint" shape="rounded" size="small">
                    {t("clothing.affected", { n: g.length })}
                  </Badge>
                )}
              </span>
              <span className="card-desc">{issueHint(lang, x.code, x.suggestion)}</span>
              {shown.length > 0 ? (
                <ul className="issue-files selectable">
                  {shown.map((n) => (
                    <li key={n} title={n}>
                      {n}
                    </li>
                  ))}
                </ul>
              ) : (
                <span className="card-desc selectable wrap">{x.message}</span>
              )}
            </div>
          </div>
        );
      })}
    </>
  );
}

function FileCard({ f }: { f: FileRow }) {
  return (
    <div className="card">
      <Cube20Regular />
      <div className="card-text">
        <span className="truncate selectable">{f.fileName}</span>
        <span className="card-desc">
          {formatBytes(f.size)}
          {f.parseError && <span style={{ color: tokens.colorPaletteRedForeground1 }}> · {f.parseError}</span>}
        </span>
      </div>
      <FileMenuButton f={f} />
    </div>
  );
}

function FileMenuButton({ f }: { f: FileRow }) {
  const { t } = useI18n();
  return (
    <Button
      appearance="subtle"
      icon={<FolderOpen20Regular />}
      title={t("common.showInExplorer")}
      aria-label={t("common.showInExplorer")}
      onClick={() => revealItemInDir(f.absPath)}
      onContextMenu={(e) => {
        e.preventDefault();
        showNativeMenu([
          { text: t("common.showInExplorer"), action: () => revealItemInDir(f.absPath) },
          { text: t("common.copyPath"), action: () => navigator.clipboard.writeText(f.absPath) },
        ]);
      }}
    />
  );
}
