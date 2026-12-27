import { useEffect, useState } from "react";
import {
  Badge, Button, Dialog, DialogActions, DialogBody, DialogContent, DialogSurface, DialogTitle, Field, Input,
  MessageBar, MessageBarBody, ProgressBar,
} from "@fluentui/react-components";
import { invoke } from "@tauri-apps/api/core";
import { open as openFile } from "@tauri-apps/plugin-dialog";
import { api, errorMessage, formatBytes } from "../api";
import { useI18n } from "../i18n";
import { useApp } from "../state";

type Plan = {
  digest: string; added: string[]; changed: string[]; unchanged: number; serverOnly: string[]; bytes: number;
};
type Interrupted = {
  backupDir: string; target: string; createdAt: string;
  state: "old" | "new" | "mixed" | "unreachable"; done: number; total: number;
};

/**
 * Updates a pack on a running server by renaming only.
 * `recovery`: no button, opens by itself when an update was interrupted.
 */
export function ServerUpdate({ source = "", target = "", recovery }: {
  source?: string; target?: string; recovery?: boolean;
}) {
  const app = useApp();
  const { lang, t } = useI18n();
  const de = lang === "de";
  const [open, setOpen] = useState(false);
  const [paths, setPaths] = useState<[string, string]>([source, target]);
  const [jobId, setJobId] = useState<number>();
  const [plan, setPlan] = useState<Plan>();
  const [message, setMessage] = useState<{ ok: boolean; text: string }>();
  const [interrupted, setInterrupted] = useState<Interrupted[]>([]);
  const job = app.jobs.find((j) => j.id === jobId);
  const busy = jobId !== undefined;

  const look = () => invoke<Interrupted[]>("server_interrupted").then((l) => {
    setInterrupted(l);
    return l.length > 0;
  }).catch((e) => {
    setMessage({ ok: false, text: errorMessage(e) });
    return false;
  });
  useEffect(() => {
    if (recovery) void look().then((found) => found && setOpen(true));
  }, []);
  useEffect(() => {
    if (!job || job.status === "running") return;
    setJobId(undefined);
    if (job.kind === "server-plan") {
      if (job.status === "completed") setPlan(job.result as Plan);
    } else {
      setPlan(undefined);
      void look();
      if (job.status === "completed") setMessage({
        ok: true,
        text: job.kind === "server-update"
          ? de ? "Update liegt bereit. Es ist nach dem nächsten Serverneustart im Spiel."
            : "The update is in place. It will be live after the next server restart."
          : de ? "Das Pack ist wieder auf dem alten Stand." : "The pack is back in its previous state.",
      });
    }
    if (job.status === "failed") setMessage({ ok: false, text: job.error ?? "" });
    if (job.status === "cancelled") setMessage({ ok: false, text: de ? "Abgebrochen. Das Pack ist unverändert." : "Cancelled. The pack is unchanged." });
  }, [job]);

  const run = async (cmd: string, args: Record<string, unknown>) => {
    setMessage(undefined);
    try {
      setJobId(await invoke<number>(cmd, args));
    } catch (e) {
      setMessage({ ok: false, text: errorMessage(e) });
    }
  };
  const edit = (i: number, path: string) => {
    setPaths(i ? [paths[0], path] : [path, paths[1]]);
    setPlan(undefined);
    setMessage(undefined);
  };
  const choose = async (i: number) => {
    const dir = await openFile({ directory: true, defaultPath: paths[i] || undefined });
    if (typeof dir === "string") edit(i, dir);
  };
  const [from, to] = paths;
  const count = plan ? plan.added.length + plan.changed.length : 0;
  const lists: [string, string[]][] = plan ? [
    [de ? "Neu" : "New", plan.added],
    [de ? "Geändert" : "Changed", plan.changed],
    [de ? "Nur auf dem Server, bleibt liegen" : "Only on the server, kept", plan.serverOnly],
  ] : [];
  const states = {
    old: de ? "alter Stand" : "old version",
    new: de ? "neuer Stand" : "new version",
    mixed: de ? "gemischter Stand" : "mixed",
    unreachable: de ? "Zielordner nicht erreichbar" : "target folder unreachable",
  };
  const label = de ? "Sicher auf Server aktualisieren" : "Update server safely";
  return (
    <>
      {!recovery && <Button onClick={() => {
        setPaths([source || from, target || to]);
        setMessage(undefined);
        setPlan(undefined);
        setOpen(true);
        void look();
      }}>{label}</Button>}
      <Dialog open={open} onOpenChange={(_, d) => !busy && setOpen(d.open)}>
        <DialogSurface style={{ maxWidth: 760 }}>
          <DialogBody>
            <DialogTitle>{label} <Badge appearance="tint" color="warning">{de ? "experimentell" : "experimental"}</Badge></DialogTitle>
            <DialogContent className="stack">
              {interrupted.map((i) => (
                <div className="card stack" key={i.backupDir} data-testid="interrupted">
                  <strong>{de ? "Unterbrochenes Update" : "Interrupted update"} · {states[i.state]}</strong>
                  <div className="selectable" style={{ overflowWrap: "anywhere" }}>{i.target}</div>
                  <div className="muted">
                    {i.state !== "unreachable" && `${i.done}/${i.total} ${de ? "Dateien neu" : "files new"} · `}
                    {de ? "Sicherung" : "Backup"}: {i.backupDir}
                  </div>
                  <div style={{ display: "flex", gap: 8 }}>
                    <Button appearance="primary" disabled={busy || i.state === "unreachable"}
                      onClick={() => void run("server_recover", { backupDir: i.backupDir, resume: true })}>
                      {de ? "Fortsetzen" : "Continue"}
                    </Button>
                    <Button disabled={busy || i.state === "unreachable"}
                      onClick={() => void run("server_recover", { backupDir: i.backupDir, resume: false })}>
                      {de ? "Zurücksetzen" : "Reset"}
                    </Button>
                  </div>
                </div>
              ))}
              {!recovery && <>
                {[de ? "Gebautes Pack" : "Built pack", de ? "Pack auf dem Server" : "Pack on the server"].map((name, i) => (
                  <Field label={name} key={name}>
                    <Input value={paths[i]} disabled={busy} onChange={(_, d) => edit(i, d.value)}
                      contentAfter={<Button size="small" disabled={busy} onClick={() => void choose(i)}>{de ? "Wählen…" : "Browse…"}</Button>} />
                  </Field>
                ))}
                <MessageBar intent="warning" layout="multiline">
                  <MessageBarBody>
                    {de
                      ? "Im Spiel noch nicht bestätigt. Am besten erst kurz vor einem Neustart aktualisieren. Startet der Server mitten im Austausch neu, kann er einen gemischten Stand laden. Der Schutz gilt nur, wenn Pack und Server-Cache auf demselben Laufwerk des Servers liegen."
                      : "Not confirmed in game yet. Best done shortly before a restart. If the server restarts during the swap it may load a mix of old and new files. Protection requires the pack and the server cache to be on the same drive of the server."}
                  </MessageBarBody>
                </MessageBar>
              </>}
              {busy && <Field validationState="none" validationMessage={job && t(`jobs.phase.${job.phase}` as Parameters<typeof t>[0])}>
                <ProgressBar value={job?.total ? job.done / job.total : undefined} />
              </Field>}
              {message && <MessageBar intent={message.ok ? "success" : "error"} layout="multiline">
                <MessageBarBody style={{ whiteSpace: "pre-wrap", overflowWrap: "anywhere" }}>{message.text}</MessageBarBody>
              </MessageBar>}
              {plan && <div data-testid="server-plan">
                <strong>{plan.added.length} {de ? "neu" : "new"} · {plan.changed.length} {de ? "geändert" : "changed"} · {plan.unchanged} {de ? "unverändert" : "unchanged"} · {plan.serverOnly.length} {de ? "nur auf dem Server" : "only on the server"}</strong>
                {count > 0 && <span className="muted"> · {formatBytes(plan.bytes)}</span>}
                {lists.filter(([, l]) => l.length).map(([name, l]) => (
                  <details key={name}>
                    <summary style={{ cursor: "pointer" }}>{name} ({l.length})</summary>
                    {l.map((f) => <div key={f} className="selectable" style={{ overflowWrap: "anywhere" }}>{f}</div>)}
                  </details>
                ))}
              </div>}
            </DialogContent>
            <DialogActions>
              {busy
                ? <Button onClick={() => void api.cancelJob(jobId)}>{t("common.cancel")}</Button>
                : <Button onClick={() => setOpen(false)}>{de ? "Schließen" : "Close"}</Button>}
              {!recovery && <>
                <Button disabled={busy || !from || !to} onClick={() => {
                  setPlan(undefined);
                  void run("server_plan", { source: from, target: to });
                }}>{de ? "Vergleichen" : "Compare"}</Button>
                <Button appearance="primary" disabled={busy || !count || interrupted.some((i) => i.target === to)}
                  onClick={() => plan && void run("server_update", { source: from, target: to, digest: plan.digest })}>
                  {de ? "Jetzt aktualisieren" : "Update now"}
                </Button>
              </>}
            </DialogActions>
          </DialogBody>
        </DialogSurface>
      </Dialog>
    </>
  );
}
