import { Layers } from "../components/Layers";
import { useCallback, useEffect, useMemo, useState } from "react";
import { Badge, Button, Dropdown, Field, Input, Option, Spinner, Switch } from "@fluentui/react-components";
import {
  Add20Regular,
  ArrowDownload20Regular,
  ArrowSwap20Regular,
  ArrowUndo20Regular,
  ChevronUp20Regular,
  Delete20Regular,
  DocumentAdd20Regular,
  FolderOpen20Regular,
  Image20Regular,
  Options20Regular,
  Rename20Regular,
  Save20Regular,
  Sparkle20Regular,
} from "@fluentui/react-icons";
import { ask, open } from "@tauri-apps/plugin-dialog";
import { save, api,
  defaultEncodeOptions,
  EncodeOptions,
  EncodeReport,
  errorMessage,
  formatBytes,
  Profile,
  StudioInfo,
  TexFormat,
} from "../api";
import { useI18n } from "../i18n";
import { useApp } from "../state";
import { Card, PageTitle, SeverityIcon, TextureTabs } from "../components/common";

const IMAGE_FILTER = [{ name: "Bilder", extensions: ["png", "jpg", "jpeg", "tga", "bmp", "webp", "dds"] }];
const fileName = (p: string) => p.split(/[\\/]/).pop() ?? p;

/** Profile and advanced compression options. */
export function EncodeOptionsEditor({
  value,
  onChange,
  disabled,
}: {
  value: EncodeOptions;
  onChange: (o: EncodeOptions) => void;
  disabled?: boolean;
}) {
  const { t } = useI18n();
  const [adv, setAdv] = useState(false);
  const profiles: Profile[] = ["quality", "balanced", "small"];
  const formats: (TexFormat | "")[] = ["", "Bc7", "Dxt5", "Dxt1", "Ati2", "A8R8G8B8"];
  const fmtLabel = (f: string) => (f ? t(`studio.fmt.${f}` as never) : t("studio.fmtAuto"));
  return (
    <div className="encode-options">
      <div className="encode-row">
        <Field label={t("studio.profile")} className="encode-field encode-profile">
          <Dropdown
            value={t(`studio.profile.${value.profile}` as never)}
            selectedOptions={[value.profile]}
            onOptionSelect={(_, d) => onChange({ ...value, profile: d.optionValue as Profile })}
            disabled={disabled}
          >
            {profiles.map((p) => (
              <Option key={p} value={p} text={t(`studio.profile.${p}` as never)}>
                {t(`studio.profile.${p}` as never)}
              </Option>
            ))}
          </Dropdown>
        </Field>
        <Button
          appearance="subtle"
          icon={adv ? <ChevronUp20Regular /> : <Options20Regular />}
          onClick={() => setAdv((a) => !a)}
          aria-expanded={adv}
        >
          {adv ? t("builder.hideAdvanced") : t("builder.showAdvanced")}
        </Button>
      </div>
      {adv && (
        <div className="encode-advanced">
          <div className="encode-row">
            <Field label={t("studio.format")} className="encode-field">
              <Dropdown
                value={fmtLabel(value.format ?? "")}
                selectedOptions={[value.format ?? ""]}
                onOptionSelect={(_, d) => onChange({ ...value, format: (d.optionValue || null) as TexFormat | null })}
                disabled={disabled}
              >
                {formats.map((f) => (
                  <Option key={f} value={f} text={fmtLabel(f)}>
                    {fmtLabel(f)}
                  </Option>
                ))}
              </Dropdown>
            </Field>
            <Field label={t("studio.maxEdge")} className="encode-field encode-small">
              <Dropdown
                value={value.maxEdge ? `${value.maxEdge} px` : t("studio.fmtAuto")}
                selectedOptions={[String(value.maxEdge ?? "")]}
                onOptionSelect={(_, d) => onChange({ ...value, maxEdge: d.optionValue ? Number(d.optionValue) : null })}
                disabled={disabled}
              >
                {["", "512", "1024", "2048", "4096"].map((m) => (
                  <Option key={m} value={m} text={m ? `${m} px` : t("studio.fmtAuto")}>
                    {m ? `${m} px` : t("studio.fmtAuto")}
                  </Option>
                ))}
              </Dropdown>
            </Field>
          </div>
          <div className="encode-switches">
            <Switch checked={value.mipmaps} label={t("studio.mipmaps")} onChange={(_, d) => onChange({ ...value, mipmaps: d.checked })} disabled={disabled} />
            <Switch checked={value.powerOfTwo} label={t("studio.pow2")} onChange={(_, d) => onChange({ ...value, powerOfTwo: d.checked })} disabled={disabled} />
            <Switch
              checked={value.recompressDds}
              label={t("studio.recompressDds")}
              onChange={(_, d) => onChange({ ...value, recompressDds: d.checked })}
              disabled={disabled}
            />
          </div>
        </div>
      )}
    </div>
  );
}

export function reportLine(t: ReturnType<typeof useI18n>["t"], r: EncodeReport): string {
  const parts = [
    `${r.width}×${r.height}`,
    typeof r.format === "string" ? r.format : JSON.stringify(r.format),
    t("studio.levels", { n: r.levels }),
    formatBytes(r.bytes),
  ];
  if (r.psnr != null) parts.push(`PSNR ${r.psnr.toFixed(1)} dB`);
  if (r.copied) parts.push(t("studio.copied"));
  return parts.concat(r.notes).join(" · ");
}

/** Texture Studio: open a .ytd, inspect, replace, compress, export and save. */
export function StudioPage() {
  const { t } = useI18n();
  const app = useApp();
  const [info, setInfo] = useState<StudioInfo | null>(null);
  const [layers,setLayers]=useState(false);
  const [sel, setSel] = useState(0);
  const [preview, setPreview] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [opts, setOpts] = useState<EncodeOptions>(defaultEncodeOptions);
  const [rename, setRename] = useState("");
  const [lastReport, setLastReport] = useState<string[]>([]);
  const [convertJob, setConvertJob] = useState<number | null>(null);

  useEffect(() => {
    let active = true;
    const path = app.pageParams.path;
    if (typeof path === "string") setBusy("open");
    const load = async () => {
      try {
        const current = await api.studioInfo();
        if (!active) return;
        if (typeof path !== "string" || current?.path === path) {
          setInfo(current);
          const first = current?.textures[0];
          if (app.pageParams.design && first && Math.max(first.width, first.height) <= 4096) setLayers(true);
          return;
        }
        if (current?.dirty && !(await ask(t("studio.discard"), { title: t("studio.unsaved"), kind: "warning" }))) {
          if (active) setInfo(current);
          return;
        }
        if (active) {
          const opened = await api.studioOpen(path);
          if (!active) return;
          setInfo(opened);
          const first = opened.textures[0];
          if (app.pageParams.design && first && Math.max(first.width, first.height) <= 4096) setLayers(true);
        }
      } catch (e) {
        if (active) app.notify("error", errorMessage(e));
      } finally {
        if (active) setBusy(null);
      }
    };
    void load();
    return () => { active = false; };
    // Load the navigation target when entering the studio.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const tex = info?.textures[sel];
  useEffect(() => {
    setRename(tex?.name ?? "");
    setPreview(null);
    if (!tex) return;
    let live = true;
    api
      .studioPreview(tex.index, 512)
      .then((p) => live && setPreview(p))
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [tex?.contentHash,tex?.index, tex?.name, tex?.bytes, tex?.width, tex?.formatName]); // eslint-disable-line react-hooks/exhaustive-deps

  const run = useCallback(
    async (label: string, f: () => Promise<StudioInfo | null | void>) => {
      setBusy(label);
      try {
        const i = await f();
        const fresh = i ?? (await api.studioInfo());
        setInfo(fresh);
        if (fresh && sel >= fresh.textures.length) setSel(Math.max(0, fresh.textures.length - 1));
      } catch (e) {
        app.notify("error", errorMessage(e));
      } finally {
        setBusy(null);
      }
    },
    [app, sel],
  );

  const confirmDiscard = async () =>
    !info?.dirty || (await ask(t("studio.discard"), { title: t("studio.unsaved"), kind: "warning" }));

  const openYtd = async () => {
    if (!(await confirmDiscard())) return;
    const p = await open({ filters: [{ name: "YTD", extensions: ["ytd"] }] });
    if (typeof p !== "string") return;
    setSel(0);
    setLastReport([]);
    run("open", () => api.studioOpen(p));
  };
  const newYtd = async () => {
    if (!(await confirmDiscard())) return;
    setSel(0);
    setLastReport([]);
    run("open", () => api.studioOpen(null));
  };
  const addImages = async () => {
    const files = await open({ multiple: true, filters: IMAGE_FILTER });
    if (!Array.isArray(files) || !files.length) return;
    run("add", async () => {
      const r = await api.studioAdd(files, opts);
      setLastReport(r.map((x, i) => `${fileName(files[i])}: ${reportLine(t, x)}`));
    });
  };
  const replace = async () => {
    if (!tex) return;
    const f = await open({ filters: IMAGE_FILTER });
    if (typeof f !== "string") return;
    run("replace", async () => {
      const r = await api.studioReplace(tex.index, f, opts);
      setLastReport([`${tex.name}: ${reportLine(t, r)}`]);
    });
  };
  const recompress = (indices: number[]) =>
    run("recompress", async () => {
      const before = info?.textures ?? [];
      const r = await api.studioRecompress(indices, opts);
      setLastReport(
        r.map(([i, x]) => `${before[i]?.name}: ${formatBytes(before[i]?.bytes ?? 0)} → ${reportLine(t, x)}`),
      );
    });
  const optimizeAll = async () => {
    if (!info) return;
    const ok = await ask(t("studio.optimizeConfirm", { n: info.textures.length }), { title: t("studio.optimizeAll") });
    if (ok) recompress(info.textures.map((x) => x.index));
  };
  const remove = async () => {
    if (!tex) return;
    if (await ask(t("studio.removeConfirm", { name: tex.name }), { title: t("studio.remove"), kind: "warning" }))
      run("remove", () => api.studioRemove(tex.index));
  };
  const doRename = () => tex && rename.trim() && rename !== tex.name && run("rename", () => api.studioRename(tex.index, rename.trim()));
  const exportTex = async (ext: "png" | "dds") => {
    if (!tex) return;
    const p = await save({ defaultPath: `${tex.name}.${ext}`, filters: [{ name: ext.toUpperCase(), extensions: [ext] }] });
    if (!p) return;
    try {
      await api.studioExport(tex.index, p);
      app.notify("success", t("studio.exported"), p);
    } catch (e) {
      app.notify("error", errorMessage(e));
    }
  };
  const doSave = async (as: boolean) => {
    if (!info) return;
    let path: string | null = null;
    if (as || !info.path) {
      const p = await save({ defaultPath: info.path ?? "textures.ytd", filters: [{ name: "YTD", extensions: ["ytd"] }] });
      if (!p) return;
      path = p;
    } else if (!(await ask(t("studio.overwriteConfirm", { path: info.path }), { title: t("studio.save"), kind: "warning" }))) {
      return;
    }
    run("save", async () => {
      const r = await api.studioSave(path);
      app.notify("success", t("studio.saved", { size: formatBytes(r.bytes) }), r.backup ? t("studio.backupAt", { path: r.backup }) : r.path);
    });
  };

  // batch conversion
  const job = useMemo(() => app.jobs.find((j) => j.id === convertJob) ?? null, [app.jobs, convertJob]);
  useEffect(() => {
    if (job && job.status !== "running") setConvertJob(null);
  }, [job]);
  const convert = async () => {
    const files = await open({ multiple: true, filters: IMAGE_FILTER });
    if (!Array.isArray(files) || !files.length) return;
    const out = await open({ directory: true, title: t("studio.convertTarget") });
    if (typeof out !== "string") return;
    try {
      setConvertJob(await api.startConvert(files, out, opts));
    } catch (e) {
      app.notify("error", errorMessage(e));
    }
  };

  const disabled = !!busy;
  if(layers&&tex&&info)return <Layers key={tex.contentHash} tex={tex} path={info.path} single={info.textures.length === 1} options={opts} close={()=>app.pageParams.design?app.navigate(app.pageParams.returnPage,{itemId:app.pageParams.returnItem,variantId:app.pageParams.returnVariant}):setLayers(false)} applied={async()=>{setInfo(await api.studioInfo());setLayers(false)}}/>;
  const quality = (
    <div className="card stack" style={{ alignItems: "stretch", margin: "4px 0" }}>
      <span className="muted">{t("studio.qualityHint")}</span>
      <EncodeOptionsEditor value={opts} onChange={setOpts} disabled={disabled} />
    </div>
  );
  const convertCard = (
    <Card icon={<Image20Regular />} title={t("studio.convert")} description={t("studio.convertHint")}>
      <Button onClick={convert} disabled={!!convertJob}>
        {convertJob ? t("studio.converting", { done: job?.done ?? 0, total: job?.total ?? 0 }) : t("studio.convertStart")}
      </Button>
    </Card>
  );
  return (
    <div className="page">
      <PageTitle
        actions={
          <>
            {typeof app.pageParams.returnItem === "number" && <Button
              onClick={() => app.navigate("clothing", {
                itemId: app.pageParams.returnItem, variantId: app.pageParams.returnVariant,
              })}>
              {t("validation.openItem")}
            </Button>}
            {info && (
              <>
                <Button icon={<DocumentAdd20Regular />} onClick={newYtd} disabled={disabled}>
                  {t("studio.new")}
                </Button>
                <Button icon={<FolderOpen20Regular />} onClick={openYtd} disabled={disabled}>
                  {t("studio.open")}
                </Button>
              </>
            )}
          </>
        }
      >
        {t("textures.title")}
      </PageTitle>
      <TextureTabs page="studio" />

      {!info && (
        <>
          <Card icon={<FolderOpen20Regular />} title={t("studio.open")} description={t("studio.openHint")}>
            {busy ? (
              <Spinner size="tiny" />
            ) : (
              <Button appearance="primary" onClick={openYtd}>
                {t("studio.chooseFile")}
              </Button>
            )}
          </Card>
          <Card icon={<DocumentAdd20Regular />} title={t("studio.new")} description={t("studio.newHint")}>
            <Button onClick={newYtd} disabled={disabled}>
              {t("common.create")}
            </Button>
          </Card>
          {convertCard}
          {quality}
        </>
      )}

      {info && (
        <>
          <div style={{ display: "flex", alignItems: "center", gap: 8, margin: "16px 0 8px", flexWrap: "wrap" }}>
            <h2 className="section-title" style={{ margin: 0, flex: 1 }}>
              {info.path ? fileName(info.path) : t("studio.untitled")}{" "}
              {info.dirty && (
                <Badge color="warning" appearance="tint">
                  {t("studio.unsaved")}
                </Badge>
              )}
            </h2>
            {busy && <Spinner size="tiny" label={t(`studio.busy.${busy}` as never)} />}
            <Button icon={<ArrowUndo20Regular />} onClick={() => run("undo", async () => void (await api.studioUndo()))} disabled={disabled || !info.canUndo}>
              {t("studio.undo")}
            </Button>
            <Button icon={<Add20Regular />} onClick={addImages} disabled={disabled}>
              {t("studio.add")}
            </Button>
            <Button icon={<Sparkle20Regular />} onClick={optimizeAll} disabled={disabled || info.textures.length === 0}>
              {t("studio.optimizeAll")}
            </Button>
            <Button icon={<Save20Regular />} onClick={() => doSave(true)} disabled={disabled || info.textures.length === 0}>
              {t("studio.saveAs")}
            </Button>
            <Button
              appearance="primary"
              icon={<Save20Regular />}
              onClick={() => doSave(false)}
              disabled={disabled || !info.dirty || info.textures.length === 0}
            >
              {t("studio.save")}
            </Button>
          </div>
          <p className="muted" style={{ margin: "0 0 8px" }}>
            {t("studio.summary", { n: info.textures.length, size: formatBytes(info.totalBytes) })} · {t("studio.saveHint")}
          </p>
          {quality}
          {lastReport.length > 0 && (
            <div className="card stack" style={{ alignItems: "flex-start" }}>
              {lastReport.map((l, i) => (
                <span key={i} className="mono muted">
                  {l}
                </span>
              ))}
            </div>
          )}
          {info.textures.length === 0 && <p className="muted">{t("studio.empty")}</p>}
          {info.textures.length > 0 && (
            <div style={{ display: "flex", gap: 12, alignItems: "flex-start", flexWrap: "wrap" }}>
              <div className="stack" style={{ flex: "1 1 320px", gap: 4, maxHeight: 560, overflow: "auto" }}>
                {info.textures.map((x, i) => (
                  <div
                    key={x.index}
                    className={"card clickable" + (i === sel ? " selected" : "")}
                    onClick={() => setSel(i)}
                    role="button"
                    style={i === sel ? { outline: "2px solid var(--accent)" } : undefined}
                  >
                    <div className="card-text">
                      <span className="mono">{x.name}</span>
                      <span className="card-desc">
                        {x.width}×{x.height} · {x.formatName} · {t("studio.levels", { n: x.levels })} · {formatBytes(x.bytes)}
                      </span>
                    </div>
                    {x.hints.map((h) => (
                      <Badge key={h} color="warning" appearance="tint" title={h}>
                        {h}
                      </Badge>
                    ))}
                  </div>
                ))}
              </div>
              {tex && (
                <div className="card stack" style={{ flex: "1 1 380px", alignItems: "stretch" }}>
                  <div
                    style={{
                      background: "repeating-conic-gradient(#8884 0% 25%, transparent 0% 50%) 50% / 16px 16px",
                      display: "flex",
                      justifyContent: "center",
                      alignItems: "center",
                      minHeight: 256,
                      borderRadius: 4,
                    }}
                  >
                    {preview ? (
                      <img src={preview} alt={tex.name} style={{ maxWidth: "100%", maxHeight: 512, imageRendering: "auto" }} />
                    ) : (
                      <Spinner size="small" />
                    )}
                  </div>
                  <div style={{ display: "flex", gap: 8, alignItems: "flex-end" }}>
                    <Field label={t("studio.name")} style={{ flex: 1 }}>
                      <Input value={rename} onChange={(_, d) => setRename(d.value)} onKeyDown={(e) => e.key === "Enter" && doRename()} disabled={disabled} />
                    </Field>
                    <Button icon={<Rename20Regular />} onClick={doRename} disabled={disabled || !rename.trim() || rename === tex.name}>
                      {t("studio.rename")}
                    </Button>
                  </div>
                  <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
                    <Button disabled={disabled||Math.max(tex.width,tex.height)>4096} onClick={()=>setLayers(true)}>{t("studio.layers")}</Button>
                    <Button icon={<ArrowSwap20Regular />} onClick={replace} disabled={disabled}>
                      {t("studio.replace")}
                    </Button>
                    <Button icon={<Sparkle20Regular />} onClick={() => recompress([tex.index])} disabled={disabled}>
                      {t("studio.recompress")}
                    </Button>
                    <Button icon={<ArrowDownload20Regular />} onClick={() => exportTex("png")} disabled={disabled}>
                      {t("studio.exportAs", { format: "PNG" })}
                    </Button>
                    <Button icon={<ArrowDownload20Regular />} onClick={() => exportTex("dds")} disabled={disabled}>
                      {t("studio.exportAs", { format: "DDS" })}
                    </Button>
                    <Button icon={<Delete20Regular />} onClick={remove} disabled={disabled}>
                      {t("studio.remove")}
                    </Button>
                  </div>
                  {tex.hints.length > 0 && <Card icon={<SeverityIcon severity={3} />} title={t("studio.hintTitle")} description={tex.hints.join(" · ")} />}
                </div>
              )}
            </div>
          )}
          <div style={{ marginTop: 24 }}>{convertCard}</div>
        </>
      )}
    </div>
  );
}
