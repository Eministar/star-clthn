import { useEffect, useState } from "react";
import { Button, Spinner } from "@fluentui/react-components";
import { ChevronRight20Regular, CheckmarkCircle24Regular, Play24Regular, Sparkle24Regular, DocumentArrowDown24Regular } from "@fluentui/react-icons";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { save } from "@tauri-apps/plugin-dialog";
import { api, errorMessage, IssueGroup, IssueRow } from "../api";
import { formatDate, issueHint, issueTitle, Key, useI18n } from "../i18n";
import { useApp } from "../state";
import { NoProject, PageTitle, SeverityIcon } from "../components/common";
import { FixPanel } from "./Fixes";

export function ValidationPage() {
  const { t, lang } = useI18n();
  const app = useApp();
  const [groups, setGroups] = useState<IssueGroup[] | null>(null);
  const [open, setOpen] = useState<string | null>(null);
  const running = app.jobs.some((j) => j.status === "running" && (j.kind === "validate" || j.kind === "import" || j.kind === "fix"));
  const [optimize, setOptimize] = useState(0);

  useEffect(() => {
    if (!app.project) return;
    api.issueGroups().then(setGroups).catch((e) => app.notify("error", errorMessage(e)));
  }, [app.project?.id, app.dataVersion]);

  if (!app.project) return <div className="page"><NoProject /></div>;
  const p = app.project;

  const run = () => api.startValidation().catch((e) => app.notify("error", errorMessage(e)));
  const exportReport = async () => {
    const path = await save({
      defaultPath: `${p.name}-bericht.html`,
      filters: [
        { name: "HTML", extensions: ["html"] },
        { name: "JSON", extensions: ["json"] },
        { name: "CSV", extensions: ["csv"] },
      ],
    });
    if (!path) return;
    try {
      await api.exportReport(path);
      app.notify("success", t("report.saved"), path);
    } catch (e) {
      app.notify("error", errorMessage(e));
    }
  };

  return (
    <div className="page">
      <PageTitle
        actions={
          <>
            <Button icon={<DocumentArrowDown24Regular />} disabled={!p.lastValidation} onClick={exportReport}>
              {t("report.export")}
            </Button>
            <Button icon={<Sparkle24Regular />} disabled={running || !app.project?.lastValidation} onClick={() => setOptimize((n) => n + 1)}>
              {t("fix.optimizeAll")}
            </Button>
            <Button appearance="primary" icon={running ? <Spinner size="tiny" /> : <Play24Regular />} disabled={running} onClick={run}>
              {running ? t("validation.running") : t("validation.run")}
            </Button>
          </>
        }
      >
        {t("validation.title")}
      </PageTitle>
      <div className="muted" style={{ marginTop: -12, marginBottom: 16, fontSize: 12 }}>
        {p.lastValidation ? t("validation.last", { date: formatDate(lang, p.lastValidation) }) : t("validation.never")}
        {" · "}
        {t("validation.fixAllSoon")}
      </div>

      <div style={{ display: "grid", gridTemplateColumns: "repeat(5, minmax(0, 1fr))", gap: 4, marginBottom: 16 }}>
        {p.issues.map((n, sev) => (
          <div key={sev} className="card" style={{ flexDirection: "column", alignItems: "flex-start", gap: 4 }}>
            <span style={{ display: "flex", alignItems: "center", gap: 6, fontSize: 12 }} className="muted">
              <SeverityIcon severity={sev} />
              {t(`validation.severity.${sev}` as Key)}
            </span>
            <span style={{ fontSize: 20, fontWeight: 600 }}>{n.toLocaleString()}</span>
          </div>
        ))}
      </div>

      {p.lastValidation && <FixPanel busy={running} optimizeSignal={optimize} />}

      {groups === null ? (
        <Spinner size="small" />
      ) : groups.length === 0 ? (
        p.lastValidation && (
          <div className="empty">
            <CheckmarkCircle24Regular style={{ fontSize: 40 }} />
            {t("validation.allClear")}
          </div>
        )
      ) : (
        groups.map((g) => {
          const key = `${g.severity}:${g.code}`;
          const isOpen = open === key;
          return (
            <div key={key} style={{ marginBottom: 4 }}>
              <div className="card clickable" onClick={() => setOpen(isOpen ? null : key)} aria-expanded={isOpen} role="button">
                <SeverityIcon severity={g.severity} />
                <div className="card-text">
                  <span>{issueTitle(lang, g.code)}</span>
                  <span className="card-desc">{t(`validation.severity.${g.severity}` as Key)}</span>
                </div>
                <span className="muted">{g.count.toLocaleString()}</span>
                <ChevronRight20Regular style={{ transform: isOpen ? "rotate(90deg)" : undefined, transition: "transform 120ms" }} />
              </div>
              {isOpen && <IssueList severity={g.severity} code={g.code} total={g.count} />}
            </div>
          );
        })
      )}
    </div>
  );
}

const PAGE = 100;

function IssueList({ severity, code, total }: { severity: number; code: string; total: number }) {
  const { t, lang } = useI18n();
  const app = useApp();
  const [rows, setRows] = useState<IssueRow[]>([]);
  const [loading, setLoading] = useState(false);

  const load = (offset: number) => {
    setLoading(true);
    api
      .listIssues(severity, code, offset, PAGE)
      .then((p) => setRows((prev) => (offset === 0 ? p.rows : [...prev, ...p.rows])))
      .catch((e) => app.notify("error", errorMessage(e)))
      .finally(() => setLoading(false));
  };
  useEffect(() => load(0), [severity, code, app.dataVersion]);

  return (
    <div style={{ padding: "4px 0 8px 32px" }}>
      {rows.map((r) => (
        <div key={r.id} className="card" style={{ alignItems: "flex-start" }}>
          <div className="card-text">
            <span className="selectable">{r.message}</span>
            <span className="card-desc" style={{ marginTop: 4 }}>
              <b>{t("validation.suggestion")}:</b> {issueHint(lang, r.code, r.suggestion)}
            </span>
          </div>
          {r.itemId !== null && (
            <Button size="small" onClick={() => app.navigate("clothing", { itemId: r.itemId })}>
              {t("validation.openItem")}
            </Button>
          )}
          {r.itemId === null && r.fileIds.length > 0 && (
            <Button
              size="small"
              onClick={async () => {
                try {
                  revealItemInDir(await api.filePath(r.fileIds[0]));
                } catch (e) {
                  app.notify("error", errorMessage(e));
                }
              }}
            >
              {t("common.showInExplorer")}
            </Button>
          )}
        </div>
      ))}
      {rows.length < total && (
        <Button appearance="subtle" disabled={loading} onClick={() => load(rows.length)} style={{ marginTop: 4 }}>
          {loading ? <Spinner size="tiny" /> : `+ ${Math.min(PAGE, total - rows.length)}`}
        </Button>
      )}
    </div>
  );
}
