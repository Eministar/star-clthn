import { useEffect, useMemo, useState } from "react";
import { Badge, Button, Spinner } from "@fluentui/react-components";
import {
  ArrowRight20Regular,
  ArrowUndo20Regular,
  Folder20Regular,
  FolderOpen20Regular,
  Merge20Regular,
} from "@fluentui/react-icons";
import { ask, open } from "@tauri-apps/plugin-dialog";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { api, errorMessage, MergeHistoryEntry, MergePlan } from "../api";
import { useI18n } from "../i18n";
import { useApp } from "../state";
import { Card, PageTitle, SeverityIcon } from "../components/common";

const fileName = (p: string) => p.split(/[\\/]/).pop() ?? p;

/** Merge clothing from one pack into another (append at the end). */
export function BuilderPage() {
  const { t, lang } = useI18n();
  const app = useApp();
  const [source, setSource] = useState("");
  const [target, setTarget] = useState("");
  const [plan, setPlan] = useState<MergePlan | null>(null);
  const [busy, setBusy] = useState(false);
  const [jobId, setJobId] = useState<number | null>(null);
  const [history, setHistory] = useState<MergeHistoryEntry[]>([]);

  const loadHistory = () => api.mergeHistory().then(setHistory).catch(() => {});
  useEffect(() => {
    loadHistory();
  }, []);

  const job = useMemo(() => app.jobs.find((j) => j.id === jobId) ?? null, [app.jobs, jobId]);
  useEffect(() => {
    if (!job || job.status === "running") return;
    setJobId(null);
    setPlan(null);
    loadHistory();
  }, [job]);

  const pick = async (set: (p: string) => void, current: string) => {
    const sel = await open({ directory: true, defaultPath: current || undefined });
    if (typeof sel === "string") {
      set(sel);
      setPlan(null);
    }
  };

  const preview = async () => {
    setBusy(true);
    try {
      setPlan(await api.planMerge(source, target));
    } catch (e) {
      app.notify("error", errorMessage(e));
    } finally {
      setBusy(false);
    }
  };

  const execute = async () => {
    if (!plan) return;
    const files = plan.items.reduce((n, i) => n + i.files.length, 0);
    const ok = await ask(t("builder.confirm", { items: plan.items.length, files, target: plan.target }), {
      title: t("builder.merge"),
      kind: "warning",
    });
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
      const n = await api.undoMerge(h.backupDir);
      app.notify("success", t("builder.undone", { files: n }));
      setPlan(null);
      loadHistory();
    } catch (e) {
      app.notify("error", errorMessage(e));
    }
  };

  const running = job?.status === "running";

  return (
    <div className="page">
      <PageTitle>{t("nav.builder")}</PageTitle>
      <h2 className="section-title" style={{ marginTop: 0 }}>
        {t("builder.mergeTitle")}
      </h2>
      <p className="muted" style={{ margin: "0 0 12px", maxWidth: 760 }}>
        {t("builder.mergeIntro")}
      </p>

      <Card icon={<Folder20Regular />} title={t("builder.source")} description={source || t("builder.sourceHint")}>
        <Button icon={<FolderOpen20Regular />} onClick={() => pick(setSource, source)} disabled={running}>
          {t("builder.choose")}
        </Button>
      </Card>
      <Card icon={<Folder20Regular />} title={t("builder.target")} description={target || t("builder.targetHint")}>
        <Button icon={<FolderOpen20Regular />} onClick={() => pick(setTarget, target)} disabled={running}>
          {t("builder.choose")}
        </Button>
      </Card>

      <div style={{ display: "flex", gap: 8, margin: "12px 0" }}>
        <Button appearance={plan ? "secondary" : "primary"} disabled={!source || !target || busy || running} onClick={preview}>
          {busy ? <Spinner size="tiny" /> : t("builder.preview")}
        </Button>
        {plan && (
          <Button
            appearance="primary"
            icon={<Merge20Regular />}
            disabled={plan.errors.length > 0 || plan.items.length === 0 || running}
            onClick={execute}
          >
            {running ? t("builder.running", { done: job?.done ?? 0, total: job?.total ?? 0 }) : t("builder.merge")}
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

          <h2 className="section-title">{t("builder.targets")}</h2>
          {plan.targets.map((tg) => (
            <Card
              key={tg.ymtPath}
              title={
                <span>
                  {tg.collection}{" "}
                  <Badge appearance="tint" shape="rounded">
                    {tg.gender === "male" ? t("builder.male") : t("builder.female")}
                  </Badge>
                </span>
              }
              description={<span className="mono">{fileName(tg.ymtPath)}</span>}
            />
          ))}

          <h2 className="section-title">{t("builder.items", { n: plan.items.length })}</h2>
          {plan.items.length === 0 && <p className="muted">{t("builder.nothing")}</p>}
          {plan.items.map((it, i) => (
            <div className="card stack" key={i}>
              <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                <b>
                  {it.slotCode}_{String(it.sourceDrawable).padStart(3, "0")}
                </b>
                <ArrowRight20Regular />
                <b>
                  {it.slotCode}_{String(it.newDrawable).padStart(3, "0")}
                </b>
                <Badge appearance="tint" shape="rounded">
                  {it.gender === "male" ? t("builder.male") : t("builder.female")}
                </Badge>
                <span className="muted">{t("builder.textures", { n: it.textures })}</span>
              </div>
              {it.files.map((f) => (
                <div key={f.to} className="mono muted truncate" title={`${f.from}\n→ ${f.to}`}>
                  {fileName(f.from)} → {fileName(f.to)}
                </div>
              ))}
            </div>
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
