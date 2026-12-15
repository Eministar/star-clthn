import { useEffect, useState } from "react";
import { ask } from "@tauri-apps/plugin-dialog";
import { Badge, Button, MessageBar, MessageBarBody, Radio, RadioGroup, Spinner } from "@fluentui/react-components";
import { ArrowUndo20Regular, Wrench20Regular } from "@fluentui/react-icons";
import { api, errorMessage, FixHistoryEntry, FixLevel, FixPlan, formatBytes } from "../api";
import { formatDate, issueTitle, T, useI18n } from "../i18n";
import { useApp } from "../state";

const SHOWN = 150;

/** Automatic fixes: choose level → preview → confirm → execute (backup + undo). */
/** `optimizeSignal` > 0: one-click optimisation – plan safe changes only (still needs confirmation). */
export function FixPanel({ busy, optimizeSignal }: { busy: boolean; optimizeSignal: number }) {
  const { t, lang } = useI18n();
  const app = useApp();
  const [level, setLevel] = useState<FixLevel>("safe");
  const [plan, setPlan] = useState<FixPlan | null>(null);
  const [planning, setPlanning] = useState(false);
  const [confirm, setConfirm] = useState(false);
  const [history, setHistory] = useState<FixHistoryEntry[]>([]);

  useEffect(() => {
    api.fixHistory().then(setHistory).catch(() => {});
    setPlan(null);
    setConfirm(false);
  }, [app.dataVersion]);

  const makePlan = async (l: FixLevel) => {
    setPlan(null);
    setPlanning(true);
    setConfirm(false);
    try {
      setPlan(await api.planFixes(l));
    } catch (e) {
      app.notify("error", errorMessage(e));
    } finally {
      setPlanning(false);
    }
  };

  useEffect(() => {
    if (optimizeSignal > 0) {
      setLevel("safe");
      makePlan("safe");
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [optimizeSignal]);

  const execute = async () => {
    if (!plan) return;
    try {
      await api.startFixes(plan);
      setPlan(null);
      setConfirm(false);
    } catch (e) {
      app.notify("error", errorMessage(e));
    }
  };
  const undo = async (h: FixHistoryEntry) => {
    if (!(await ask(t("fix.undoConfirm", { n: h.files }), { title: t("fix.undo"), kind: "warning" }))) return;
    try {
      await api.startUndoFixes(h.backupDir);
    } catch (e) {
      app.notify("error", errorMessage(e));
    }
  };

  const reason = (r: string) => (r === "manual" ? t("fix.reasonManual") : r === "level" ? t("fix.reasonLevel") : r);

  return (
    <div className="card stack" style={{ alignItems: "stretch", marginBottom: 16 }}>
      <b>{t("fix.title")}</b>
      <RadioGroup
        layout="horizontal"
        value={level}
        onChange={(_, d) => {
          setLevel(d.value as FixLevel);
          setPlan(null);
        }}
        disabled={busy || planning}
      >
        <Radio value="safe" label={t("fix.safe")} />
        <Radio value="standard" label={t("fix.standard")} />
        <Radio value="maximum" label={t("fix.maximum")} />
      </RadioGroup>
      <div className="muted" style={{ fontSize: 12 }}>
        {t(level === "safe" ? "fix.safeDesc" : level === "standard" ? "fix.standardDesc" : "fix.maximumDesc")}
      </div>
      <div style={{ display: "flex", gap: 8 }}>
        <Button icon={planning ? <Spinner size="tiny" /> : <Wrench20Regular />} disabled={busy || planning} onClick={() => makePlan(level)}>
          {t("fix.preview")}
        </Button>
      </div>

      {plan && (
        <div className="stack" style={{ alignItems: "stretch" }}>
          {plan.actions.length === 0 ? (
            <div className="muted">{t("fix.nothing")}</div>
          ) : (
            <>
              <div>
                {t("fix.summary", { files: plan.actions.length, textures: plan.textureCount, renames: plan.renameCount })}
                {plan.lossyCount > 0 && (
                  <Badge color="warning" appearance="tint" style={{ marginLeft: 8 }}>
                    {t("fix.lossy", { n: plan.lossyCount })}
                  </Badge>
                )}
              </div>
              <div style={{ maxHeight: 280, overflow: "auto", border: "1px solid var(--colorNeutralStroke2, #8884)", borderRadius: 4 }}>
                {plan.actions.slice(0, SHOWN).map((a) => (
                  <div key={a.fileId} className="list-row" style={{ padding: "6px 10px" }}>
                    <div className="mono truncate" title={a.path}>
                      {a.fileName}
                      {a.renameTo && <span className="muted"> → {a.renameTo}</span>}
                    </div>
                    {a.textures.map((x) => (
                      <div key={x.texture} className="muted" style={{ fontSize: 12, paddingLeft: 12 }}>
                        {x.texture}: {x.width}×{x.height} {x.format}, {x.levels} Mips → {x.result}
                        {x.lossy ? ` · ${t("fix.lossyShort")}` : ` · ${t("fix.lossless")}`}
                      </div>
                    ))}
                  </div>
                ))}
                {plan.actions.length > SHOWN && <div className="muted" style={{ padding: 8 }}>+ {plan.actions.length - SHOWN}</div>}
              </div>
              {!confirm ? (
                <div style={{ marginTop: 4 }}>
                  <Button appearance="primary" disabled={busy || planning} onClick={() => setConfirm(true)}>
                    {t("fix.execute")}
                  </Button>
                </div>
              ) : (
                <MessageBar intent="warning">
                  <MessageBarBody>
                    <div style={{ marginBottom: 8 }}>
                      {t("fix.confirm", { files: plan.actions.length })}
                      {plan.lossyCount > 0 && ` ${t("fix.confirmLossy")}`}
                    </div>
                    <div style={{ display: "flex", gap: 8 }}>
                      <Button appearance="primary" disabled={busy || planning} onClick={execute}>
                        {t("fix.confirmYes")}
                      </Button>
                      <Button onClick={() => setConfirm(false)}>{t("common.cancel")}</Button>
                    </div>
                  </MessageBarBody>
                </MessageBar>
              )}
            </>
          )}
          {plan.notFixed.length > 0 && (
            <details>
              <summary className="muted">{t("fix.notFixed", { n: plan.notFixed.reduce((s, x) => s + x.count, 0) })}</summary>
              {plan.notFixed.map((n) => (
                <div key={n.code + n.reason} className="muted" style={{ fontSize: 12, paddingLeft: 12 }}>
                  {issueTitle(lang, n.code)} ({n.count}): {reason(n.reason)}
                </div>
              ))}
            </details>
          )}
          <div className="muted" style={{ fontSize: 12 }}>{t("fix.notIngame")}</div>
        </div>
      )}

      {history.length > 0 && (
        <details>
          <summary className="muted">{t("fix.history", { n: history.length })}</summary>
          {history.map((h) => (
            <div key={h.backupDir} style={{ display: "flex", alignItems: "center", gap: 8, padding: "4px 0" }}>
              <span>{formatDate(lang, h.createdAt)}</span>
              <Badge appearance="tint">{t(h.level === "safe" ? "fix.safe" : h.level === "standard" ? "fix.standard" : "fix.maximum")}</Badge>
              <span className="muted">{t("fix.historyFiles", { n: h.files })}</span>
              <Button size="small" icon={<ArrowUndo20Regular />} disabled={busy || planning} onClick={() => undo(h)} style={{ marginLeft: "auto" }}>
                {t("fix.undo")}
              </Button>
            </div>
          ))}
        </details>
      )}
    </div>
  );
}

export function fixResultText(t: T, result: any): string {
  if (result?.undo) return t("fix.undoResult", { n: result.undo.restored, skipped: result.undo.skipped.length });
  const f = result?.fix;
  if (!f) return "";
  return t("fix.result", {
    files: f.files.length,
    failed: f.failed.length,
    before: formatBytes(f.bytesBefore),
    after: formatBytes(f.bytesAfter),
  });
}
