import { Button, ProgressBar } from "@fluentui/react-components";
import { Dismiss20Regular } from "@fluentui/react-icons";
import { api } from "../api";
import { Key, useI18n } from "../i18n";
import { useApp } from "../state";

/** Slim progress strip for running background jobs. Never blocks the UI. */
export function JobsBar() {
  const { t } = useI18n();
  const { jobs } = useApp();
  const running = jobs.filter((j) => j.status === "running");
  if (running.length === 0) return null;
  return (
    <div style={{ padding: "8px 40px 0", display: "flex", flexDirection: "column", gap: 6 }}>
      {running.map((j) => {
        const phaseKey = `jobs.phase.${j.phase}` as Key;
        const phase = t(phaseKey) === phaseKey ? j.phase : t(phaseKey);
        const title = j.kind === "import" ? t("jobs.import") : j.kind === "validate" ? t("jobs.validate") : j.title;
        const value = j.total > 0 ? j.done / j.total : undefined;
        return (
          <div key={j.id} className="card" style={{ minHeight: 0, padding: "8px 12px" }}>
            <div style={{ flex: 1, minWidth: 0 }}>
              <div style={{ display: "flex", justifyContent: "space-between", fontSize: 12, marginBottom: 4 }}>
                <span>
                  <b>{title}</b> · {phase}
                </span>
                <span className="muted">
                  {j.total > 0 ? `${j.done.toLocaleString()} / ${j.total.toLocaleString()}` : j.done > 0 ? j.done.toLocaleString() : ""}
                </span>
              </div>
              <ProgressBar value={value} thickness="medium" />
            </div>
            <Button
              appearance="subtle"
              size="small"
              icon={<Dismiss20Regular />}
              aria-label={t("jobs.cancel")}
              title={t("jobs.cancel")}
              onClick={() => api.cancelJob(j.id)}
            />
          </div>
        );
      })}
    </div>
  );
}
