import { useEffect, useMemo, useState } from "react";
import { Badge, Button, Dropdown, Field, Input, Option, Radio, RadioGroup, Spinner, Switch, Tab, TabList } from "@fluentui/react-components";
import {
  Add20Regular,
  ArrowDownload20Regular,
  Delete20Regular,
  ArrowRight20Regular,
  ArrowUndo20Regular,
  Beaker20Regular,
  Folder20Regular,
  FolderOpen20Regular,
  Image20Regular,
  Merge20Regular,
} from "@fluentui/react-icons";
import { ask, open, save } from "@tauri-apps/plugin-dialog";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import {
  api,
  defaultEncodeOptions,
  defaultPackOptions,
  EncodeOptions,
  errorMessage,
  formatBytes,
  MergeHistoryEntry,
  MergeItem,
  MergePlan,
  MergeTarget,
  PackOptions,
  SourceEntry,
} from "../api";
import { EncodeOptionsEditor } from "./Studio";
import { defaultSelection, SourceItems, SourceSelection, toRequestSelection } from "./BuilderSources";
import { useI18n } from "../i18n";
import { useApp } from "../state";
import { Card, PageTitle, SeverityIcon } from "../components/common";

const fileName = (p: string) => p.split(/[\\/]/).pop() ?? p;
const pad = (n: number) => String(n).padStart(3, "0");
const letter = (i: number) => String.fromCharCode(97 + i);

const COMPONENT_CODES = ["head", "berd", "hair", "uppr", "lowr", "hand", "feet", "teef", "accs", "task", "decl", "jbib"];
const PROP_CODES = [
  "p_head", "p_eyes", "p_ears", "p_mouth", "p_lhand", "p_rhand", "p_lwrist",
  "p_rwrist", "p_hip", "p_lfoot", "p_rfoot", "ph_lhand", "ph_rhand",
];

type Mode = "pack" | "textures";
type TargetMode = "existing" | "new";
const sanitizeName = (s: string) => s.toLowerCase().replace(/[^a-z0-9_]/g, "_").replace(/^_+/, "");
interface SlotChoice {
  key: string;
  kind: "component" | "prop";
  index: number;
  code: string;
  count: number;
}

function slotChoices(t: MergeTarget | undefined): SlotChoice[] {
  if (!t) return [];
  const comps = t.components
    .filter(([, n]) => n > 0)
    .map(([id, n]) => ({ key: `c${id}`, kind: "component" as const, index: id, code: COMPONENT_CODES[id] ?? `#${id}`, count: n }));
  const props = t.anchors
    .filter(([, n]) => n > 0)
    .map(([id, n]) => ({ key: `p${id}`, kind: "prop" as const, index: id, code: PROP_CODES[id] ?? `p_#${id}`, count: n }));
  return [...comps, ...props];
}

/** Resource Builder: append clothing or texture variations to an existing addon pack. */
export function BuilderPage() {
  const { t, lang } = useI18n();
  const app = useApp();
  const [mode, setMode] = useState<Mode>("pack");
  const [sources, setSources] = useState<string[]>([]);
  const [existingTarget, setExistingTarget] = useState("");
  const [targetMode, setTargetMode] = useState<TargetMode>("existing");
  const [newParent, setNewParent] = useState("");
  const [newName, setNewName] = useState("");
  const [scan, setScan] = useState<SourceEntry[] | null>(null);
  const [scanWarnings, setScanWarnings] = useState<string[]>([]);
  const [scanning, setScanning] = useState(false);
  const [selection, setSelection] = useState<SourceSelection>(new Map());
  const [options, setOptions] = useState<PackOptions>(defaultPackOptions);
  const [advanced, setAdvanced] = useState(false);
  const isNew = mode === "pack" && targetMode === "new";
  const sep = newParent.includes("/") && !newParent.includes("\\") ? "/" : "\\";
  const target = isNew ? (newParent && newName ? newParent.replace(/[\\/]+$/, "") + sep + newName : "") : existingTarget;
  const [plan, setPlan] = useState<MergePlan | null>(null);
  const [busy, setBusy] = useState(false);
  const [jobId, setJobId] = useState<number | null>(null);
  const [history, setHistory] = useState<MergeHistoryEntry[]>([]);

  // "textures" mode
  const [collections, setCollections] = useState<MergeTarget[]>([]);
  const [infoErrors, setInfoErrors] = useState<string[]>([]);
  const [gender, setGender] = useState<"male" | "female" | "">("");
  const [slotKey, setSlotKey] = useState("");
  const [drawable, setDrawable] = useState("0");
  const [texFiles, setTexFiles] = useState<string[]>([]);
  const [texOpts, setTexOpts] = useState<EncodeOptions>(defaultEncodeOptions);
  const hasImages = texFiles.some((f) => !f.toLowerCase().endsWith(".ytd"));

  const loadHistory = () => api.mergeHistory().then(setHistory).catch(() => {});
  useEffect(() => {
    loadHistory();
  }, []);

  // list source items whenever sources or target change (pack mode)
  useEffect(() => {
    if (mode !== "pack" || sources.length === 0) {
      setScan(null);
      return;
    }
    let live = true;
    setScanning(true);
    api
      .scanSources(sources, isNew ? null : existingTarget || null)
      .then((r) => {
        if (!live) return;
        setScan(r.items);
        setScanWarnings(r.warnings);
        setSelection(defaultSelection(r.items, options.skipDuplicates));
      })
      .catch((e) => live && (setScan(null), app.notify("error", errorMessage(e))))
      .finally(() => live && setScanning(false));
    return () => {
      live = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [mode, sources, existingTarget, isNew]);

  const refreshInfo = async (dir: string) => {
    try {
      const info = await api.packInfo(dir);
      setCollections(info.targets);
      setInfoErrors(info.errors);
      setGender((g) => (g && info.targets.some((c) => c.gender === g) ? g : info.targets[0]?.gender ?? ""));
    } catch (e) {
      setCollections([]);
      setInfoErrors([errorMessage(e)]);
    }
  };

  const job = useMemo(() => app.jobs.find((j) => j.id === jobId) ?? null, [app.jobs, jobId]);
  useEffect(() => {
    if (!job || job.status === "running") return;
    setJobId(null);
    setPlan(null);
    if (job.status === "completed") {
      setTexFiles([]);
      if (isNew) {
        // the new pack exists now: continue with it as an existing target
        setExistingTarget(target);
        setTargetMode("existing");
      } else setSources((s) => [...s]); // rescan: duplicates changed
    }
    loadHistory();
    if (target) refreshInfo(target);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [job]);

  useEffect(() => {
    if (mode === "textures" && target) refreshInfo(target);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [mode, target]);

  const collection = collections.find((c) => c.gender === gender);
  const slots = useMemo(() => slotChoices(collection), [collection]);
  const slot = slots.find((s) => s.key === slotKey);
  useEffect(() => {
    if (slots.length && !slot) setSlotKey(slots[0].key);
  }, [slots, slot]);
  const drawableNum = Number.parseInt(drawable, 10);
  const drawableValid = !!slot && Number.isInteger(drawableNum) && drawableNum >= 0 && drawableNum < slot.count;

  const addSource = async () => {
    const sel = await open({ directory: true, multiple: true });
    const list = Array.isArray(sel) ? sel : typeof sel === "string" ? [sel] : [];
    if (list.length) {
      setSources((s) => [...s, ...list.filter((p) => !s.includes(p))]);
      setPlan(null);
    }
  };

  const pickFolder = async (set: (p: string) => void, current: string) => {
    const sel = await open({ directory: true, defaultPath: current || undefined });
    if (typeof sel === "string") {
      set(sel);
      setPlan(null);
    }
  };

  const pickTextures = async () => {
    const sel = await open({
      multiple: true,
      filters: [{ name: "YTD / Bilder", extensions: ["ytd", "png", "jpg", "jpeg", "tga", "bmp", "webp", "dds"] }],
    });
    if (Array.isArray(sel) && sel.length) {
      setTexFiles(sel.slice().sort((a, b) => fileName(a).localeCompare(fileName(b))));
      setPlan(null);
    }
  };

  const changed = () => setPlan(null);

  const preview = async () => {
    setBusy(true);
    try {
      if (mode === "pack") {
        const sel = scan ? toRequestSelection(scan, selection) : null;
        setPlan(
          await api.planRequest(
            { type: "pack", sources, selection: sel, options, newResource: isNew },
            target,
          ),
        );
      } else if (slot && gender) {
        // images are compressed into .ytd files in a private staging folder first
        const files = hasImages ? await api.stageTextures(texFiles, texOpts) : texFiles;
        setPlan(await api.planAddTextures(target, gender, slot.kind, slot.index, drawableNum, files));
      }
    } catch (e) {
      app.notify("error", errorMessage(e));
    } finally {
      setBusy(false);
    }
  };

  const execute = async () => {
    if (!plan) return;
    const files = plan.items.reduce((n, i) => n + i.files.length, 0);
    const msg =
      mode === "pack"
        ? t(isNew ? "builder.confirmNew" : "builder.confirm", {
            items: plan.items.length,
            files,
            target: plan.target,
            modified: plan.summary.filesModified,
          })
        : t("builder.texConfirm", { files, target: plan.target });
    const ok = await ask(msg, { title: mode === "pack" ? t("builder.merge") : t("builder.texAdd"), kind: "warning" });
    if (!ok) return;
    try {
      setJobId(await api.startMerge(plan));
    } catch (e) {
      app.notify("error", errorMessage(e));
    }
  };

  const undo = async (h: MergeHistoryEntry) => {
    const ok = await ask(t("builder.undoConfirm", { files: h.files, target: h.target }), {
      title: t("builder.undo"),
      kind: "warning",
    });
    if (!ok) return;
    try {
      const r = await api.undoMerge(h.backupDir);
      app.notify("success", t("builder.undone", { files: r.removed }));
      if (r.keptModified.length)
        app.notify("warning", t("builder.keptModified", { n: r.keptModified.length }), r.keptModified.map(fileName).join(", "));
      setPlan(null);
      loadHistory();
      if (target) refreshInfo(target);
    } catch (e) {
      app.notify("error", errorMessage(e));
    }
  };

  const exportMapping = async () => {
    if (!plan) return;
    const path = await save({
      defaultPath: "id-mapping.csv",
      filters: [
        { name: "CSV", extensions: ["csv"] },
        { name: "JSON", extensions: ["json"] },
      ],
    });
    if (!path) return;
    try {
      const n = await api.exportMapping(plan, path);
      app.notify("success", t("builder.mappingSaved", { n }), path);
    } catch (e) {
      app.notify("error", errorMessage(e));
    }
  };

  const testkit = async () => {
    const out = await open({ directory: true, title: t("builder.testkitPick") });
    if (typeof out !== "string") return;
    try {
      const r = await api.buildTestkit(target, out);
      app.notify("success", t("builder.testkitDone", { n: r.collections }), r.dir);
      revealItemInDir(r.dir);
    } catch (e) {
      app.notify("error", errorMessage(e));
    }
  };

  const running = job?.status === "running";
  const canPreview =
    !!target && !busy && !running && (mode === "pack" ? sources.length > 0 && !scanning && (!scan || selection.size > 0) : drawableValid && texFiles.length > 0 && !!gender);
  const genderLabel = (g: string) => (g === "male" ? t("builder.male") : t("builder.female"));

  return (
    <div className="page">
      <PageTitle>{t("nav.builder")}</PageTitle>
      <TabList
        selectedValue={mode}
        onTabSelect={(_, d) => {
          setMode(d.value as Mode);
          setPlan(null);
        }}
        style={{ marginBottom: 12, marginLeft: -12 }}
      >
        <Tab value="pack" icon={<Merge20Regular />} disabled={running}>
          {t("builder.tabPack")}
        </Tab>
        <Tab value="textures" icon={<Image20Regular />} disabled={running}>
          {t("builder.tabTextures")}
        </Tab>
      </TabList>
      <p className="muted" style={{ margin: "0 0 12px", maxWidth: 760 }}>
        {mode === "pack" ? t("builder.mergeIntro") : t("builder.texIntro")}
      </p>

      {mode === "pack" && (
        <RadioGroup
          layout="horizontal"
          value={targetMode}
          onChange={(_, d) => {
            setTargetMode(d.value as TargetMode);
            setPlan(null);
          }}
          disabled={running}
          style={{ marginBottom: 8 }}
        >
          <Radio value="existing" label={t("builder.targetExisting")} />
          <Radio value="new" label={t("builder.targetNew")} />
        </RadioGroup>
      )}
      {isNew ? (
        <div className="card" style={{ flexWrap: "wrap" }}>
          <Folder20Regular />
          <div className="card-text" style={{ flex: "1 1 220px" }}>
            <span>{t("builder.newPack")}</span>
            <span className="card-desc">{target || t("builder.newPackHint")}</span>
          </div>
          <Field label={t("builder.newName")} orientation="horizontal">
            <Input
              value={newName}
              placeholder="star_clothing"
              onChange={(_, d) => {
                setNewName(sanitizeName(d.value));
                setPlan(null);
              }}
              disabled={running}
              style={{ width: 180 }}
            />
          </Field>
          <Button icon={<FolderOpen20Regular />} onClick={() => pickFolder(setNewParent, newParent)} disabled={running}>
            {t("builder.newParent")}
          </Button>
        </div>
      ) : (
      <Card icon={<Folder20Regular />} title={t("builder.target")} description={target || t("builder.targetHint")}>
        {target && (
          <Button appearance="subtle" icon={<Beaker20Regular />} onClick={testkit} disabled={running} title={t("builder.testkitHint")}>
            {t("builder.testkit")}
          </Button>
        )}
        <Button icon={<FolderOpen20Regular />} onClick={() => pickFolder(setExistingTarget, existingTarget)} disabled={running}>
          {t("builder.choose")}
        </Button>
      </Card>
      )}

      {mode === "pack" && (
        <>
          <Card
            icon={<Folder20Regular />}
            title={t("builder.sources", { n: sources.length })}
            description={sources.length ? "" : t("builder.sourceHint")}
          >
            <Button icon={<Add20Regular />} onClick={addSource} disabled={running}>
              {t("builder.addSource")}
            </Button>
          </Card>
          {sources.map((s) => (
            <div key={s} className="card" style={{ padding: "4px 12px", minHeight: 0 }}>
              <span className="mono truncate" style={{ flex: 1 }} title={s}>
                {s}
              </span>
              <Button
                appearance="subtle"
                icon={<Delete20Regular />}
                aria-label={t("builder.removeSource")}
                title={t("builder.removeSource")}
                disabled={running}
                onClick={() => {
                  setSources((l) => l.filter((x) => x !== s));
                  setPlan(null);
                }}
              />
            </div>
          ))}
          {scanning && <Spinner size="small" label={t("builder.scanning")} style={{ margin: 8 }} />}
          {scanWarnings.length > 0 && !scanning && (
            <p className="muted" title={scanWarnings.join("\n")}>
              {t("builder.scanWarnings", { n: scanWarnings.length })}
            </p>
          )}
          {scan && !scanning && (
            <SourceItems
              items={scan}
              selection={selection}
              onChange={(s) => {
                setSelection(s);
                setPlan(null);
              }}
              disabled={running}
            />
          )}
          <Button appearance="transparent" onClick={() => setAdvanced((a) => !a)} style={{ alignSelf: "flex-start" }}>
            {advanced ? t("builder.hideAdvanced") : t("builder.showAdvanced")}
          </Button>
          {advanced && (
            <div className="card stack" style={{ alignItems: "flex-start" }}>
              <Field label={t("builder.maxPerCollection")} hint={t("builder.maxPerCollectionHint")}>
                <Input
                  type="number"
                  min={1}
                  max={255}
                  value={String(options.maxPerCollection)}
                  onChange={(_, d) => {
                    const n = Math.max(1, Math.min(255, Number.parseInt(d.value, 10) || 1));
                    setOptions((o) => ({ ...o, maxPerCollection: n }));
                    setPlan(null);
                  }}
                  disabled={running}
                  style={{ width: 100 }}
                />
              </Field>
              <Switch
                checked={options.shopMeta}
                label={t("builder.optShopMeta")}
                onChange={(_, d) => {
                  setOptions((o) => ({ ...o, shopMeta: d.checked }));
                  setPlan(null);
                }}
                disabled={running}
              />
              <Switch
                checked={options.skipDuplicates}
                label={t("builder.optSkipDup")}
                onChange={(_, d) => {
                  setOptions((o) => ({ ...o, skipDuplicates: d.checked }));
                  if (scan) setSelection(defaultSelection(scan, d.checked));
                  setPlan(null);
                }}
                disabled={running}
              />
            </div>
          )}
        </>
      )}

      {mode === "textures" && target && (
        <>
          {infoErrors.map((e, i) => (
            <Card key={"ie" + i} icon={<SeverityIcon severity={1} />} title={e} />
          ))}
          {collections.length > 0 && (
            <div className="card" style={{ flexWrap: "wrap" }}>
              <div className="card-text" style={{ flex: "1 1 200px" }}>
                <span>{t("builder.texItem")}</span>
                <span className="card-desc">
                  {slot ? t("builder.texRange", { code: slot.code, max: pad(slot.count - 1) }) : collection?.collection}
                </span>
              </div>
              <Dropdown
                aria-label={t("builder.gender")}
                value={gender ? genderLabel(gender) : ""}
                selectedOptions={[gender]}
                onOptionSelect={(_, d) => {
                  setGender(d.optionValue as "male" | "female");
                  changed();
                }}
                disabled={running}
                style={{ minWidth: 120 }}
              >
                {collections.map((c) => (
                  <Option key={c.gender} value={c.gender} text={genderLabel(c.gender)}>
                    {genderLabel(c.gender)}
                  </Option>
                ))}
              </Dropdown>
              <Dropdown
                aria-label={t("builder.slot")}
                value={slot?.code ?? ""}
                selectedOptions={[slotKey]}
                onOptionSelect={(_, d) => {
                  setSlotKey(d.optionValue ?? "");
                  changed();
                }}
                disabled={running}
                style={{ minWidth: 120 }}
              >
                {slots.map((s) => (
                  <Option key={s.key} value={s.key} text={s.code}>
                    {`${s.code} (${s.count})`}
                  </Option>
                ))}
              </Dropdown>
              <Input
                aria-label={t("builder.drawable")}
                type="number"
                min={0}
                max={slot ? slot.count - 1 : undefined}
                value={drawable}
                onChange={(_, d) => {
                  setDrawable(d.value);
                  changed();
                }}
                disabled={running}
                style={{ width: 90 }}
              />
            </div>
          )}
          {slot && drawable !== "" && !drawableValid && (
            <Card icon={<SeverityIcon severity={2} />} title={t("builder.texNoItem", { code: slot.code, max: pad(slot.count - 1) })} />
          )}
          <Card
            icon={<Image20Regular />}
            title={t("builder.texFiles")}
            description={texFiles.length ? texFiles.map(fileName).join(", ") : t("builder.texFilesHint")}
          >
            <Button icon={<Add20Regular />} onClick={pickTextures} disabled={running}>
              {t("builder.texChoose")}
            </Button>
          </Card>
          {hasImages && (
            <div className="card stack" style={{ alignItems: "stretch" }}>
              <span className="muted">{t("builder.texImagesNote")}</span>
              <EncodeOptionsEditor
                value={texOpts}
                onChange={(o) => {
                  setTexOpts(o);
                  changed();
                }}
                disabled={running}
              />
            </div>
          )}
        </>
      )}

      <div style={{ display: "flex", gap: 8, margin: "12px 0" }}>
        <Button appearance={plan ? "secondary" : "primary"} disabled={!canPreview} onClick={preview}>
          {busy ? <Spinner size="tiny" /> : t("builder.preview")}
        </Button>
        {plan && (
          <Button
            appearance="primary"
            icon={mode === "pack" ? <Merge20Regular /> : <Add20Regular />}
            disabled={plan.errors.length > 0 || plan.items.length === 0 || running}
            onClick={execute}
          >
            {running
              ? t("builder.running", { done: job?.done ?? 0, total: job?.total ?? 0 })
              : mode === "pack"
                ? t("builder.merge")
                : t("builder.texAdd")}
          </Button>
        )}
      </div>

      {plan && (
        <>
          {plan.errors.map((e, i) => (
            <Card key={"e" + i} icon={<SeverityIcon severity={1} />} title={e} />
          ))}
          {plan.warnings.map((w, i) => (
            <Card key={"w" + i} icon={<SeverityIcon severity={2} />} title={w} />
          ))}

          {mode === "pack" && (
            <>
              <h2 className="section-title">{t("builder.summary")}</h2>
              <div className="card stack" style={{ alignItems: "flex-start" }}>
                <span>
                  {t("builder.sumLine", {
                    models: plan.summary.models,
                    textures: plan.summary.textures,
                    copied: plan.summary.filesCopied,
                    size: formatBytes(plan.summary.addedBytes),
                  })}
                </span>
                <span className="muted">
                  {t("builder.sumWrites", { created: plan.summary.filesCreated, modified: plan.summary.filesModified })}
                  {plan.summary.duplicates > 0 && " · " + t("builder.sumDup", { n: plan.summary.duplicates })}
                </span>
                {plan.summary.newCollections.length > 0 && (
                  <span>{t("builder.sumNewColl", { list: plan.summary.newCollections.join(", ") })}</span>
                )}
                {plan.writes.map((w) => (
                  <div key={w.path} className="mono muted truncate" title={w.path}>
                    {w.action === "create" ? "+ " : "~ "}
                    {fileName(w.path)}{" "}
                    <Badge size="small" appearance="outline">
                      {t(`builder.write.${w.kind}`)}
                    </Badge>
                  </div>
                ))}
                <span className="muted">{t("builder.notIngame")}</span>
                {plan.items.length > 0 && (
                  <Button size="small" icon={<ArrowDownload20Regular />} onClick={exportMapping}>
                    {t("builder.exportMapping")}
                  </Button>
                )}
              </div>
              <h2 className="section-title">{t("builder.targets")}</h2>
              {plan.targets.map((tg) => (
                <Card
                  key={tg.ymtPath}
                  title={
                    <span>
                      {tg.collection}{" "}
                      <Badge appearance="tint" shape="rounded">
                        {genderLabel(tg.gender)}
                      </Badge>{" "}
                      {tg.isNew && (
                        <Badge color="brand" appearance="tint" shape="rounded">
                          {t("builder.newBadge")}
                        </Badge>
                      )}
                    </span>
                  }
                  description={<span className="mono">{fileName(tg.ymtPath)}</span>}
                />
              ))}
            </>
          )}

          <h2 className="section-title">
            {mode === "pack" ? t("builder.items", { n: plan.items.length }) : t("builder.texPreview")}
          </h2>
          {plan.items.length === 0 && <p className="muted">{t("builder.nothing")}</p>}
          {plan.items.map((it, i) => (
            <PlanItem key={i} it={it} genderLabel={genderLabel} />
          ))}
        </>
      )}

      {history.length > 0 && (
        <>
          <h2 className="section-title">{t("builder.history")}</h2>
          {history.map((h) => (
            <Card
              key={h.backupDir}
              title={fileName(h.target)}
              description={`${new Date(h.createdAt).toLocaleString(lang)} · ${t("builder.filesAdded", { n: h.files })}`}
            >
              <Button appearance="subtle" onClick={() => revealItemInDir(h.backupDir)}>
                {t("builder.showBackup")}
              </Button>
              <Button icon={<ArrowUndo20Regular />} onClick={() => undo(h)} disabled={running}>
                {t("builder.undo")}
              </Button>
            </Card>
          ))}
        </>
      )}
    </div>
  );
}

function PlanItem({ it, genderLabel }: { it: MergeItem; genderLabel: (g: string) => string }) {
  const { t } = useI18n();
  const name = (n: number) => `${it.slotCode}_${pad(n)}`;
  return (
    <div className="card stack">
      <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
        {it.mode === "new" ? (
          <>
            <b>{name(it.sourceDrawable)}</b>
            <ArrowRight20Regular />
            <b>{name(it.newDrawable)}</b>
          </>
        ) : (
          <b>{name(it.newDrawable)}</b>
        )}
        <Badge appearance="tint" shape="rounded">
          {genderLabel(it.gender)}
        </Badge>
        <span className="muted mono">{it.targetCollection}</span>
        <span className="muted">
          {it.mode === "new"
            ? t("builder.textures", { n: it.textures })
            : t("builder.texLetters", {
                n: it.textures,
                from: letter(it.firstTexture),
                to: letter(it.firstTexture + it.textures - 1),
                before: it.firstTexture,
              })}
        </span>
      </div>
      {it.files.map((f) => (
        <div key={f.to} className="mono muted truncate" title={`${f.from}\n→ ${f.to}`}>
          {fileName(f.from)} → {fileName(f.to)}
        </div>
      ))}
    </div>
  );
}
