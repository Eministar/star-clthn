import { useEffect, useMemo, useRef, useState } from "react";
import { ask, open } from "@tauri-apps/plugin-dialog";
import {
  Badge,
  Button,
  Checkbox,
  Dialog,
  DialogActions,
  DialogBody,
  DialogContent,
  DialogSurface,
  DialogTitle,
  Input,
  MessageBar,
  MessageBarBody,
  Spinner,
  Toolbar,
  ToolbarButton,
  ToolbarDivider,
  tokens,
} from "@fluentui/react-components";
import {
  Add20Regular,
  ArrowDown20Regular,
  ArrowReset20Regular,
  ArrowSwap20Regular,
  ArrowUndo20Regular,
  ArrowUp20Regular,
  Copy20Regular,
  Color20Regular,
  Delete20Regular,
  ReOrderDotsVertical20Regular,
} from "@fluentui/react-icons";
import {
  api,
  ChangeHistoryEntry,
  defaultEncodeOptions,
  errorMessage,
  formatBytes,
  VariantInfo,
  VariantPlan,
  VariantSource,
  VariantTarget,
} from "../api";
import { formatDate, useI18n } from "../i18n";
import { isCommandKey, isMac } from "../platform";
import { useApp } from "../state";
import { GeneratedRow, VariantGenerator } from "../components/VariantGenerator";

interface Row {
  key: string;
  source: VariantSource;
  label: string;
  /** description shown under the name */
  desc: string;
}

const IMAGE_EXT = ["png", "jpg", "jpeg", "tga", "bmp", "webp", "dds"];
const baseName = (p: string) => p.split(/[\\/]/).pop() ?? p;
const letterOf = (i: number) => String.fromCharCode(97 + i);
let keySeq = 0;
const nextKey = () => `k${++keySeq}`;

function rowsFromInfo(info: VariantInfo): Row[] {
  return info.variants.map((v) => ({
    key: nextKey(),
    source: { type: "existing", letter: v.letter },
    label: v.label ?? "",
    desc: `${v.width}×${v.height} · ${v.format}${v.race ? ` · ${v.race}` : ""} · ${formatBytes(v.size)}`,
  }));
}

/** Variant manager of one drawable / prop (dialog). */
export function VariantEditor({ itemId, name, open: isOpen, onClose }: { itemId: number; name: string; open: boolean; onClose: () => void }) {
  const { t, lang } = useI18n();
  const app = useApp();
  const [target, setTarget] = useState<VariantTarget | null>(null);
  const [info, setInfo] = useState<VariantInfo | null>(null);
  const [rows, setRows] = useState<Row[]>([]);
  const [sel, setSel] = useState<Set<string>>(new Set());
  const anchor = useRef<string | null>(null);
  const [plan, setPlan] = useState<VariantPlan | null>(null);
  const [ack, setAck] = useState(false);
  const [busy, setBusy] = useState(false);
  const [generating, setGenerating] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [history, setHistory] = useState<ChangeHistoryEntry[]>([]);
  const dragKey = useRef<string | null>(null);
  const [dropKey, setDropKey] = useState<string | null>(null);
  const running = app.jobs.some((j) => j.status === "running" && ["variants", "change", "import", "validate", "fix"].includes(j.kind));

  const load = async () => {
    setLoadError(null);
    setPlan(null);
    setAck(false);
    setGenerating(false);
    try {
      const tg = await api.variantTargetForItem(itemId);
      setTarget(tg);
      const i = await api.variantInfo(tg);
      setInfo(i);
      setRows(rowsFromInfo(i));
      setSel(new Set());
      setHistory(await api.changeHistory("variants"));
    } catch (e) {
      setLoadError(errorMessage(e));
    }
  };

  useEffect(() => {
    if (isOpen) load();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [isOpen, itemId, app.dataVersion]);

  const edit = (f: (r: Row[]) => Row[]) => {
    setRows((r) => f(r));
    setPlan(null);
    setAck(false);
  };

  const sourcesEqualInfo = useMemo(
    () =>
      !!info &&
      rows.length === info.variants.length &&
      rows.every((r, i) => r.source.type === "existing" && r.source.letter === info.variants[i].letter),
    [rows, info],
  );
  const labelsChanged = !!info && sourcesEqualInfo && rows.some((r, i) => (r.label || "") !== (info.variants[i].label ?? ""));

  const selected = rows.filter((r) => sel.has(r.key));

  const click = (e: React.MouseEvent, key: string) => {
    if (e.shiftKey && anchor.current) {
      const a = rows.findIndex((r) => r.key === anchor.current);
      const b = rows.findIndex((r) => r.key === key);
      const [lo, hi] = a < b ? [a, b] : [b, a];
      setSel(new Set(rows.slice(lo, hi + 1).map((r) => r.key)));
    } else if (e.ctrlKey || e.metaKey) {
      const s = new Set(sel);
      s.has(key) ? s.delete(key) : s.add(key);
      setSel(s);
      anchor.current = key;
    } else {
      setSel(new Set([key]));
      anchor.current = key;
    }
  };

  const pickFiles = async (multiple: boolean): Promise<string[]> => {
    const r = await open({ multiple, filters: [{ name: "YTD / Bilder", extensions: ["ytd", ...IMAGE_EXT] }] });
    const files = Array.isArray(r) ? r : r ? [r] : [];
    if (!files.length) return [];
    const images = files.filter((f) => IMAGE_EXT.includes(f.split(".").pop()!.toLowerCase()));
    if (!images.length) return files;
    // images are compressed into .ytd files in a private staging folder first
    setBusy(true);
    try {
      const staged = await api.stageTextures(images, defaultEncodeOptions);
      let k = 0;
      return files.map((f) => (images.includes(f) ? staged[k++] : f));
    } catch (e) {
      app.notify("error", errorMessage(e));
      return [];
    } finally {
      setBusy(false);
    }
  };

  const add = async () => {
    const files = await pickFiles(true);
    if (!files.length) return;
    edit((r) => [...r, ...files.map((f) => ({ key: nextKey(), source: { type: "file", path: f } as VariantSource, label: "", desc: t("variants.newFile", { name: baseName(f) }) }))]);
  };
  const replace = async () => {
    if (selected.length !== 1) return;
    const [f] = await pickFiles(false);
    if (!f) return;
    const k = selected[0].key;
    edit((r) => r.map((x) => (x.key === k ? { ...x, source: { type: "file", path: f }, desc: t("variants.newFile", { name: baseName(f) }) } : x)));
  };
  const fileOf = (r: Row) => {
    const s = r.source;
    return (s.type === "file" ? s.path : info?.variants.find((v) => v.letter === s.letter)?.file) ?? "";
  };
  const generated = (made: GeneratedRow[], swap: boolean) => {
    const row = (g: GeneratedRow): Row => ({
      key: nextKey(), source: { type: "file", path: g.path }, label: g.label, desc: t("generate.new"),
    });
    edit((r) => swap
      ? r.map((x) => { const g = made.find((m) => m.sourceKey === x.key); return g ? row(g) : x; })
      : [...r, ...made.map(row)]);
    setSel(new Set());
    setGenerating(false);
  };
  const duplicate = () => {
    if (!selected.length) return;
    edit((r) => [
      ...r,
      ...selected.map((x) => ({
        ...x,
        key: nextKey(),
        desc: x.source.type === "existing" ? t("variants.copyOf", { letter: x.source.letter }) : x.desc,
      })),
    ]);
  };
  const remove = () => {
    if (!selected.length) return;
    edit((r) => r.filter((x) => !sel.has(x.key)));
    setSel(new Set());
  };
  const move = (dir: -1 | 1) => {
    edit((r) => {
      const a = [...r];
      const idx = a.map((x, i) => (sel.has(x.key) ? i : -1)).filter((i) => i >= 0);
      if (!idx.length) return r;
      if (dir < 0 && idx[0] === 0) return r;
      if (dir > 0 && idx[idx.length - 1] === a.length - 1) return r;
      const order = dir < 0 ? idx : [...idx].reverse();
      for (const i of order) [a[i], a[i + dir]] = [a[i + dir], a[i]];
      return a;
    });
  };
  const dropOn = (key: string) => {
    const from = dragKey.current;
    dragKey.current = null;
    setDropKey(null);
    if (!from || from === key) return;
    edit((r) => {
      const moving = sel.has(from) ? r.filter((x) => sel.has(x.key)) : r.filter((x) => x.key === from);
      const rest = r.filter((x) => !moving.includes(x));
      const at = rest.findIndex((x) => x.key === key);
      const pos = at < 0 ? rest.length : at;
      return [...rest.slice(0, pos), ...moving, ...rest.slice(pos)];
    });
  };

  const onKey = (e: React.KeyboardEvent) => {
    if ((e.target as HTMLElement).tagName === "INPUT") return;
    if (e.key === "Delete" || (isMac && e.key === "Backspace")) {
      e.preventDefault();
      remove();
    } else if (isCommandKey(e) && e.key.toLowerCase() === "d") {
      e.preventDefault();
      duplicate();
    } else if (e.altKey && e.key === "ArrowUp") {
      e.preventDefault();
      move(-1);
    } else if (e.altKey && e.key === "ArrowDown") {
      e.preventDefault();
      move(1);
    } else if (isCommandKey(e) && e.key.toLowerCase() === "a") {
      e.preventDefault();
      setSel(new Set(rows.map((r) => r.key)));
    }
  };

  const preview = async () => {
    if (!target) return;
    setBusy(true);
    try {
      setPlan(await api.planVariants({ target, items: rows.map((r) => r.source) }));
      setAck(false);
    } catch (e) {
      app.notify("error", errorMessage(e));
    } finally {
      setBusy(false);
    }
  };
  const execute = async () => {
    if (!plan) return;
    try {
      await api.startVariants(plan, rows.map((r) => r.label.trim() || null));
      setPlan(null);
    } catch (e) {
      app.notify("error", errorMessage(e));
    }
  };
  const saveLabels = async () => {
    if (!target) return;
    try {
      await api.setVariantLabels(target, rows.map((r) => r.label.trim() || null));
      app.notify("success", t("variants.labelsSaved"));
      setInfo(await api.variantInfo(target));
    } catch (e) {
      app.notify("error", errorMessage(e));
    }
  };
  const undo = async (h: ChangeHistoryEntry) => {
    if (!(await ask(t("variants.undoConfirm"), { title: h.title, kind: "warning" }))) return;
    try {
      await api.startUndoChange(h.backupDir);
    } catch (e) {
      app.notify("error", errorMessage(e));
    }
  };

  const blocked = !!info && info.problems.length > 0;
  const canPreview = !!info && !blocked && !sourcesEqualInfo && rows.length > 0 && rows.length <= 26;

  return (
    <Dialog open={isOpen} onOpenChange={(_, d) => !d.open && onClose()} modalType="modal">
      <DialogSurface style={{ maxWidth: 860, width: "90vw" }} onKeyDown={onKey}>
        <DialogBody>
          <DialogTitle>{t("variants.title", { name })}</DialogTitle>
          <DialogContent>
            {loadError && (
              <MessageBar intent="error">
                <MessageBarBody>{loadError}</MessageBarBody>
              </MessageBar>
            )}
            {!info && !loadError && <Spinner />}
            {info && (
              <div className="stack" style={{ alignItems: "stretch", gap: 8 }}>
                <div className="muted" style={{ fontSize: 12 }}>
                  {info.collection} · {t("variants.free", { used: rows.length, free: Math.max(0, 26 - rows.length) })}
                </div>
                {blocked && (
                  <MessageBar intent="error">
                    <MessageBarBody>
                      {t("variants.problems")}
                      <ul style={{ margin: "4px 0 0 16px", padding: 0 }}>
                        {info.problems.map((p) => (
                          <li key={p}>{p}</li>
                        ))}
                      </ul>
                    </MessageBarBody>
                  </MessageBar>
                )}
                <Toolbar size="small" style={{ padding: 0, flexWrap: "wrap" }}>
                  <ToolbarButton icon={<Add20Regular />} disabled={blocked || busy || rows.length >= 26} onClick={add}>
                    {t("variants.add")}
                  </ToolbarButton>
                  <ToolbarButton icon={<Color20Regular />} disabled={blocked || busy || !rows.length || generating} onClick={() => { if (!selected.length) setSel(new Set([rows[0].key])); setGenerating(true); }}>
                    {t("generate.title")}
                  </ToolbarButton>
                  {/* only what works right now */}
                  {selected.length > 0 && <>
                  <ToolbarButton icon={<ArrowSwap20Regular />} disabled={blocked || selected.length !== 1} onClick={replace}>
                    {t("variants.replace")}
                  </ToolbarButton>
                  <ToolbarButton icon={<Copy20Regular />} disabled={blocked || !selected.length || rows.length + selected.length > 26} onClick={duplicate}>
                    {t("variants.duplicate")}
                  </ToolbarButton>
                  <ToolbarButton icon={<Delete20Regular />} disabled={blocked || !selected.length} onClick={remove}>
                    {t("variants.delete")}
                  </ToolbarButton>
                  <ToolbarDivider />
                  <ToolbarButton icon={<ArrowUp20Regular />} disabled={blocked || !selected.length} onClick={() => move(-1)} aria-label={t("variants.up")} title={t("variants.up")} />
                  <ToolbarButton icon={<ArrowDown20Regular />} disabled={blocked || !selected.length} onClick={() => move(1)} aria-label={t("variants.down")} title={t("variants.down")} />
                  </>}
                  {(!sourcesEqualInfo || labelsChanged) && <ToolbarButton icon={<ArrowReset20Regular />} onClick={() => edit(() => rowsFromInfo(info))}>
                    {t("variants.reset")}
                  </ToolbarButton>}
                </Toolbar>
                <div className="muted" style={{ fontSize: 11 }}>{t("variants.dragHint")}</div>
                <div
                  role="listbox"
                  aria-multiselectable
                  tabIndex={0}
                  style={{ maxHeight: 340, overflow: "auto", border: `1px solid ${tokens.colorNeutralStroke2}`, borderRadius: 4 }}
                >
                  {rows.map((r, i) => {
                    const isSel = sel.has(r.key);
                    const orig = r.source.type === "existing" ? r.source.letter : null;
                    const changed = orig !== letterOf(i);
                    return (
                      <div
                        key={r.key}
                        role="option"
                        aria-selected={isSel}
                        draggable={!blocked}
                        onDragStart={() => {
                          dragKey.current = r.key;
                        }}
                        onDragOver={(e) => {
                          e.preventDefault();
                          setDropKey(r.key);
                        }}
                        onDragLeave={() => setDropKey((k) => (k === r.key ? null : k))}
                        onDrop={() => dropOn(r.key)}
                        onClick={(e) => click(e, r.key)}
                        style={{
                          display: "flex",
                          alignItems: "center",
                          gap: 10,
                          padding: "6px 10px",
                          cursor: "default",
                          background: isSel ? tokens.colorSubtleBackgroundSelected : undefined,
                          borderTop: dropKey === r.key ? `2px solid ${tokens.colorBrandStroke1}` : "2px solid transparent",
                        }}
                      >
                        <ReOrderDotsVertical20Regular style={{ color: tokens.colorNeutralForeground3, cursor: "grab" }} />
                        <span
                          style={{
                            width: 26,
                            height: 26,
                            borderRadius: 4,
                            display: "flex",
                            alignItems: "center",
                            justifyContent: "center",
                            fontWeight: 600,
                            background: changed ? tokens.colorPaletteYellowBackground2 : tokens.colorNeutralBackground3,
                          }}
                          title={orig && changed ? `${orig.toUpperCase()} → ${letterOf(i).toUpperCase()}` : undefined}
                        >
                          {letterOf(i).toUpperCase()}
                        </span>
                        <div style={{ flex: 1, minWidth: 0, fontSize: 12 }}>
                          <div className="truncate">
                            {orig ? (
                              <>
                                {orig !== letterOf(i) && <span className="muted">{orig} → </span>}
                                {r.desc}
                              </>
                            ) : (
                              r.desc
                            )}
                          </div>
                        </div>
                        <Input
                          size="small"
                          value={r.label}
                          placeholder={t("variants.labelPlaceholder")}
                          onClick={(e) => e.stopPropagation()}
                          onChange={(_, d) => {
                            const v = d.value;
                            setRows((rs) => rs.map((x) => (x.key === r.key ? { ...x, label: v } : x)));
                          }}
                          style={{ width: 200 }}
                        />
                      </div>
                    );
                  })}
                </div>

                {generating && <VariantGenerator
                  sources={selected.map((r) => ({ key: r.key, file: fileOf(r), label: r.label.trim() }))}
                  free={26 - rows.length} onDone={generated} onCancel={() => setGenerating(false)} />}

                {plan && (
                  <div className="stack" style={{ alignItems: "stretch", gap: 6 }}>
                    {plan.errors.length > 0 && (
                      <MessageBar intent="error">
                        <MessageBarBody>{plan.errors.join(" · ")}</MessageBarBody>
                      </MessageBar>
                    )}
                    {plan.warnings.map((w) => (
                      <MessageBar key={w} intent="warning">
                        <MessageBarBody>{w}</MessageBarBody>
                      </MessageBar>
                    ))}
                    {plan.errors.length === 0 && (
                      <>
                        <div style={{ fontSize: 12 }}>
                          {plan.rows.map((r) => (
                            <div key={r.letter} className="mono" style={{ display: "flex", gap: 8 }}>
                              <b>{r.letter}</b>
                              <Badge size="small" appearance="tint" color={r.action === "keep" ? "informative" : r.action === "new" ? "success" : "warning"}>
                                {t(`variants.action.${r.action}` as any)}
                              </Badge>
                              <span className="truncate">{r.fileName}</span>
                            </div>
                          ))}
                        </div>
                        <div className="muted" style={{ fontSize: 12 }}>
                          {t("variants.ops", { n: plan.ops.length })} · {t("variants.notIngame")}
                        </div>
                        {plan.indexChanges.length > 0 && (
                          <Checkbox checked={ack} onChange={(_, d) => setAck(!!d.checked)} label={t("variants.ack")} />
                        )}
                      </>
                    )}
                  </div>
                )}

                {history.length > 0 && (
                  <details>
                    <summary className="muted" style={{ fontSize: 12 }}>
                      {t("variants.history", { n: history.length })}
                    </summary>
                    {history.slice(0, 10).map((h) => (
                      <div key={h.backupDir} style={{ display: "flex", alignItems: "center", gap: 8, fontSize: 12, padding: "2px 0" }}>
                        <span>{formatDate(lang, h.createdAt)}</span>
                        <span className="muted truncate">{h.title}</span>
                        <Button size="small" icon={<ArrowUndo20Regular />} disabled={running} onClick={() => undo(h)} style={{ marginLeft: "auto" }}>
                          {t("fix.undo")}
                        </Button>
                      </div>
                    ))}
                  </details>
                )}
              </div>
            )}
          </DialogContent>
          <DialogActions>
            {labelsChanged && (
              <Button onClick={saveLabels} disabled={running}>
                {t("variants.saveLabels")}
              </Button>
            )}
            {!plan || plan.errors.length > 0 ? (
              <Button appearance="primary" disabled={!canPreview || busy || running || generating} icon={busy ? <Spinner size="tiny" /> : undefined} onClick={preview}>
                {t("variants.preview")}
              </Button>
            ) : (
              <Button appearance="primary" disabled={running || (plan.indexChanges.length > 0 && !ack)} onClick={execute}>
                {t("variants.execute")}
              </Button>
            )}
            <Button onClick={onClose}>{t("common.close")}</Button>
          </DialogActions>
        </DialogBody>
      </DialogSurface>
    </Dialog>
  );
}

export function variantResultText(t: (k: any, p?: any) => string, result: any): string {
  const c = result?.change;
  if (result?.undo) return t("fix.undoResult", { n: result.undo.restored, skipped: result.undo.skipped.length });
  if (!c) return "";
  return t("variants.result", { moved: c.moved, copied: c.copied, deleted: c.deleted });
}
