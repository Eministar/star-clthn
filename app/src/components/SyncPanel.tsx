// Network drive sync: link a local pack folder with a folder on a network
// drive, see what changed on either side, pull/push with confirmation.
import { useEffect, useRef, useState } from "react";
import {
  Badge,
  Button,
  Dialog,
  DialogActions,
  DialogBody,
  DialogContent,
  DialogSurface,
  DialogTitle,
  Field,
  Input,
  MessageBar,
  MessageBarBody,
  ProgressBar,
  Select,
  Spinner,
} from "@fluentui/react-components";
import {
  Add24Regular,
  ArrowDownload20Regular,
  ArrowSync20Regular,
  ArrowUpload20Regular,
  Delete20Regular,
  FolderOpen20Regular,
  PlugDisconnected20Regular,
  Warning20Regular,
} from "@fluentui/react-icons";
import { listen } from "@tauri-apps/api/event";
import { ServerUpdate } from "./ServerUpdate";
import { ask, open } from "@tauri-apps/plugin-dialog";
import {
  api,
  ChangeHistoryEntry,
  errorMessage,
  formatBytes,
  SourceRow,
  SyncEntry,
  SyncLinkInfo,
  SyncProgress,
  SyncStatus,
  SyncSummary,
} from "../api";
import { formatDate, Lang, useI18n } from "../i18n";
import { useApp } from "../state";

const de = {
  title: "Netzlaufwerk-Sync",
  hint: "Verknüpfe einen lokalen Pack-Ordner mit einem Ordner auf dem Netzlaufwerk. Die App prüft alle zwei Minuten auf Änderungen. Übernommen wird nur, was du bestätigst – überschriebene Dateien werden vorher gesichert.",
  add: "Verknüpfung hinzufügen",
  none: "Noch keine Verknüpfung.",
  name: "Name",
  local: "Lokaler Ordner",
  remote: "Ordner auf dem Netzlaufwerk",
  remoteHint: "z. B. Z:\\Server\\resources\\[clothing]\\mein-pack oder \\\\server\\freigabe\\mein-pack",
  pickSource: "Importierten Pack wählen …",
  browse: "Durchsuchen",
  create: "Verknüpfen",
  cancel: "Abbrechen",
  check: "Prüfen",
  checking: "Vergleiche …",
  pull: "Pull",
  push: "Push",
  remove: "Verknüpfung entfernen",
  removeConfirm: "Verknüpfung „{name}“ entfernen? Es werden keine Dateien gelöscht – weder lokal noch auf dem Laufwerk.",
  lastSync: "Zuletzt synchronisiert",
  never: "noch nie",
  inSync: "Alles synchron",
  pullCount: "{n} auf dem Laufwerk geändert",
  pushCount: "{n} lokal geändert",
  conflictCount: "{n} Konflikte",
  lockedBy: "Wird gerade aktualisiert von {who}",
  groupPull: "Auf dem Laufwerk geändert → Pull",
  groupPush: "Lokal geändert → Push",
  groupConflict: "Auf beiden Seiten geändert",
  conflictHint: "Konflikte werden nie automatisch aufgelöst. Wähle pro Datei, welche Version gelten soll.",
  undecided: "Offen lassen",
  allLocal: "Alle: lokale Version",
  allRemote: "Alle: Laufwerk-Version",
  allNewer: "Jeweils die neuere",
  reset: "Zurücksetzen",
  newerLocal: "lokal neuer",
  newerRemote: "Laufwerk neuer",
  newerSummary: "{l} lokal neuer · {r} auf dem Laufwerk neuer",
  decided: "{n} von {total} entschieden",
  showAll: "Alle {n} anzeigen",
  keepLocal: "Lokal behalten (Push)",
  keepRemote: "Vom Laufwerk (Pull)",
  download: "neu/geändert",
  deleteLocal: "auf dem Laufwerk gelöscht",
  upload: "neu/geändert",
  deleteRemote: "lokal gelöscht",
  confirmPullTitle: "Vom Netzlaufwerk holen?",
  confirmPushTitle: "Auf das Netzlaufwerk übertragen?",
  confirmPull: "{n} Dateien werden lokal aktualisiert ({bytes}), {d} gelöscht. Lokale Dateien, die dabei überschrieben oder gelöscht werden, werden vorher gesichert. Danach wird der Pack neu eingelesen.",
  confirmPush: "{n} Dateien werden auf dem Netzlaufwerk aktualisiert ({bytes}), {d} gelöscht. Dateien auf dem Laufwerk, die dabei überschrieben oder gelöscht werden, werden vorher lokal gesichert. Während des Push ist das Laufwerk für andere gesperrt.",
  undoHint: "Lässt sich unten unter „Letzte Synchronisierungen“ rückgängig machen.",
  history: "Letzte Synchronisierungen",
  sides: "lokal {l} · Laufwerk {r}",
  undo: "Rückgängig",
  undoConfirm: "Diese Synchronisierung rückgängig machen? Die gesicherten Dateien werden wiederhergestellt – nur Dateien, die seitdem niemand verändert hat. Betroffene Dateien erscheinen danach als Konflikt, damit du neu entscheiden kannst.",
  started: "{dir} gestartet",
  remoteChanged: "Änderungen auf dem Netzlaufwerk",
  remoteChangedBody: "{name}: {n} Dateien geändert – unter Projekte → Netzlaufwerk-Sync holen.",
  unreachable: "Netzlaufwerk nicht erreichbar",
  more: "… und {n} weitere",
  scanLocal: "Lese lokalen Ordner … {n} Dateien gefunden",
  scanRemote: "Lese Netzlaufwerk … {n} Dateien gefunden",
  compare: "Vergleiche {done} von {total} Dateien",
  hash: "Lese geänderte Dateien {done} von {total}",
  bytesRead: "{bytes} gelesen",
  reading: "liest {file}",
  stop: "Abbrechen",
  cancelled: "Vergleich abgebrochen.",
};
const en: typeof de = {
  title: "Network drive sync",
  hint: "Link a local pack folder with a folder on a network drive. The app checks for changes every two minutes. Only what you confirm is applied – overwritten files are backed up first.",
  add: "Add link",
  none: "No link yet.",
  name: "Name",
  local: "Local folder",
  remote: "Folder on the network drive",
  remoteHint: "e.g. Z:\\Server\\resources\\[clothing]\\my-pack or \\\\server\\share\\my-pack",
  pickSource: "Pick an imported pack …",
  browse: "Browse",
  create: "Link",
  cancel: "Cancel",
  check: "Check",
  checking: "Comparing …",
  pull: "Pull",
  push: "Push",
  remove: "Remove link",
  removeConfirm: "Remove link “{name}”? No files are deleted – neither locally nor on the drive.",
  lastSync: "Last synced",
  never: "never",
  inSync: "Everything in sync",
  pullCount: "{n} changed on the drive",
  pushCount: "{n} changed locally",
  conflictCount: "{n} conflicts",
  lockedBy: "Currently being updated by {who}",
  groupPull: "Changed on the drive → pull",
  groupPush: "Changed locally → push",
  groupConflict: "Changed on both sides",
  conflictHint: "Conflicts are never resolved automatically. Choose which version wins per file.",
  undecided: "Leave open",
  allLocal: "All: local version",
  allRemote: "All: drive version",
  allNewer: "Newer one each",
  reset: "Reset",
  newerLocal: "local newer",
  newerRemote: "drive newer",
  newerSummary: "{l} newer locally · {r} newer on the drive",
  decided: "{n} of {total} decided",
  showAll: "Show all {n}",
  keepLocal: "Keep local (push)",
  keepRemote: "From drive (pull)",
  download: "new/changed",
  deleteLocal: "deleted on the drive",
  upload: "new/changed",
  deleteRemote: "deleted locally",
  confirmPullTitle: "Pull from the network drive?",
  confirmPushTitle: "Push to the network drive?",
  confirmPull: "{n} files are updated locally ({bytes}), {d} deleted. Local files that get overwritten or deleted are backed up first. The pack is re-imported afterwards.",
  confirmPush: "{n} files are updated on the network drive ({bytes}), {d} deleted. Files on the drive that get overwritten or deleted are backed up locally first. The drive is locked for others during the push.",
  undoHint: "Can be undone below under “Recent syncs”.",
  history: "Recent syncs",
  sides: "local {l} · drive {r}",
  undo: "Undo",
  undoConfirm: "Undo this sync? The backed-up files are restored – only files nobody changed since. Affected files then show up as conflicts so you can decide again.",
  started: "{dir} started",
  remoteChanged: "Changes on the network drive",
  remoteChangedBody: "{name}: {n} files changed – pull them under Projects → Network drive sync.",
  unreachable: "Network drive not reachable",
  more: "… and {n} more",
  scanLocal: "Reading local folder … {n} files found",
  scanRemote: "Reading network drive … {n} files found",
  compare: "Comparing {done} of {total} files",
  hash: "Reading changed files {done} of {total}",
  bytesRead: "{bytes} read",
  reading: "reading {file}",
  stop: "Cancel",
  cancelled: "Comparison cancelled.",
};

function useT() {
  const { lang } = useI18n();
  const s = lang === "de" ? de : en;
  return (k: keyof typeof de, v: Record<string, string | number> = {}) =>
    s[k].replace(/\{(\w+)\}/g, (_, x) => String(v[x] ?? ""));
}

type Choice = "" | "local" | "remote";

export function SyncPanel({ sources }: { sources: SourceRow[] }) {
  const t = useT();
  const app = useApp();
  const [links, setLinks] = useState<SyncLinkInfo[]>([]);
  const [addOpen, setAddOpen] = useState(false);

  const reload = () => api.syncLinks().then(setLinks).catch((e) => app.notify("error", errorMessage(e)));
  useEffect(() => {
    reload();
  }, [app.project?.id]);

  return (
    <>
      <div className="section-title sync-title">
        <span>{t("title")}</span>
        <Button size="small" icon={<Add24Regular />} onClick={() => setAddOpen(true)}>
          {t("add")}
        </Button>
      </div>
      <div className="muted" style={{ fontSize: 12, marginBottom: 8 }}>
        {t("hint")}
      </div>
      {links.length === 0 && <div className="muted">{t("none")}</div>}
      {links.map((l) => (
        <SyncLinkCard key={l.id} link={l} onRemoved={reload} onSynced={reload} />
      ))}
      <SyncHistory />
      {addOpen && (
        <AddLinkDialog
          sources={sources}
          onClose={() => setAddOpen(false)}
          onAdded={() => {
            setAddOpen(false);
            reload();
          }}
        />
      )}
    </>
  );
}

function AddLinkDialog({
  sources,
  onClose,
  onAdded,
}: {
  sources: SourceRow[];
  onClose: () => void;
  onAdded: () => void;
}) {
  const t = useT();
  const app = useApp();
  const [name, setName] = useState("");
  const [local, setLocal] = useState("");
  const [remote, setRemote] = useState("");
  const [busy, setBusy] = useState(false);
  const pick = async (set: (v: string) => void) => {
    const sel = await open({ directory: true, multiple: false });
    if (typeof sel === "string") set(sel);
  };
  const submit = async () => {
    setBusy(true);
    try {
      await api.syncAddLink(name, local, remote);
      onAdded();
    } catch (e) {
      app.notify("error", errorMessage(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog open onOpenChange={(_, d) => !d.open && onClose()}>
      <DialogSurface>
        <DialogBody>
          <DialogTitle>{t("add")}</DialogTitle>
          <DialogContent className="stack">
            <Field label={t("local")} required>
              {sources.length > 0 && (
                <Select
                  value=""
                  onChange={(_, d) => {
                    const s = sources.find((x) => x.rootPath === d.value);
                    if (s) {
                      setLocal(s.rootPath);
                      if (!name) setName(s.resourceName);
                    }
                  }}
                  style={{ marginBottom: 6 }}
                >
                  <option value="">{t("pickSource")}</option>
                  {sources.map((s) => (
                    <option key={s.id} value={s.rootPath}>
                      {s.resourceName}
                    </option>
                  ))}
                </Select>
              )}
              <div className="sync-path-row">
                <Input value={local} onChange={(_, d) => setLocal(d.value)} style={{ flex: 1 }} />
                <Button icon={<FolderOpen20Regular />} onClick={() => pick(setLocal)}>
                  {t("browse")}
                </Button>
              </div>
            </Field>
            <Field label={t("remote")} hint={t("remoteHint")} required>
              <div className="sync-path-row">
                <Input value={remote} onChange={(_, d) => setRemote(d.value)} style={{ flex: 1 }} />
                <Button icon={<FolderOpen20Regular />} onClick={() => pick(setRemote)}>
                  {t("browse")}
                </Button>
              </div>
            </Field>
            <Field label={t("name")}>
              <Input value={name} onChange={(_, d) => setName(d.value)} />
            </Field>
          </DialogContent>
          <DialogActions>
            <Button onClick={onClose}>{t("cancel")}</Button>
            <Button appearance="primary" disabled={!local || !remote || busy} onClick={submit}>
              {busy ? <Spinner size="tiny" /> : t("create")}
            </Button>
          </DialogActions>
        </DialogBody>
      </DialogSurface>
    </Dialog>
  );
}

function SyncLinkCard({
  link,
  onRemoved,
  onSynced,
}: {
  link: SyncLinkInfo;
  onRemoved: () => void;
  onSynced: () => void;
}) {
  const t = useT();
  const { lang } = useI18n();
  const app = useApp();
  const [status, setStatus] = useState<SyncStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [progress, setProgress] = useState<SyncProgress | null>(null);
  const [choices, setChoices] = useState<Record<string, Choice>>({});
  const [confirm, setConfirm] = useState<"pull" | "push" | null>(null);
  const jobRef = useRef<number | null>(null);

  const check = async () => {
    setLoading(true);
    try {
      const st = await api.syncStatus(link.id);
      setStatus(st);
      setError(null);
      setChoices((c) => {
        const keep: Record<string, Choice> = {};
        for (const e of st.entries) if (e.action === "conflict" && c[e.path]) keep[e.path] = c[e.path];
        return keep;
      });
    } catch (e) {
      if ((e as { code?: string })?.code === "cancelled") {
        app.notify("info", t("cancelled"));
      } else {
        setError(errorMessage(e));
      }
    } finally {
      setLoading(false);
    }
  };
  useEffect(() => {
    check();
  }, [link.id]);
  // live progress of a comparison (also the automatic one in the background)
  useEffect(() => {
    const un1 = listen<SyncProgress & { linkId: string }>("sync-progress", (ev) => {
      if (ev.payload.linkId === link.id) setProgress(ev.payload);
    });
    const un2 = listen<string>("sync-progress-end", (ev) => {
      if (ev.payload === link.id) setProgress(null);
    });
    return () => {
      un1.then((f) => f());
      un2.then((f) => f());
    };
  }, [link.id]);
  // background check found something new → refresh this card
  useEffect(() => {
    const un = listen<SyncSummary[]>("sync-status", (ev) => {
      const s = ev.payload.find((x) => x.linkId === link.id);
      if (s && !loading && s.fingerprint && s.fingerprint !== status?.fingerprint) check();
    });
    return () => {
      un.then((f) => f());
    };
  }, [link.id, status?.fingerprint, loading]);
  // our pull/push finished → compare again
  useEffect(() => {
    const id = jobRef.current;
    if (id == null) return;
    const j = app.jobs.find((x) => x.id === id);
    if (j && j.status !== "running") {
      jobRef.current = null;
      if(j.title==="Safe Sync") void inspectSafe(false);
      check();
      onSynced();
    }
  }, [app.jobs]);

  const [safe,setSafe]=useState<Awaited<ReturnType<typeof api.safePlan>>>();
  const [planning,setPlanning]=useState(false);
  const de=lang==="de";
  const inspectSafe=async(probe:boolean)=>{
    setPlanning(true);
    try{setSafe(await api.safePlan(link.id,take("local"),probe))}
    catch(e){setSafe(undefined);app.notify("error",errorMessage(e))}
    finally{setPlanning(false)}
  };
  const uploadSafe=async()=>{
    if(!safe||!await ask(de?"Geprüfte Änderungen für den nächsten Start bereitstellen? Der Server benötigt star-deploy prestart vor dem Start.":"Stage verified changes? The server must run star-deploy prestart before starting.",{title:"Safe Sync",kind:"warning"}))return;
    try{jobRef.current=await api.safeStage(link.id,take("local"),safe.digest);setSafe(undefined)}
    catch(e){app.notify("error",errorMessage(e))}
  };
  const running = jobRef.current != null;
  const busyChecking = loading || progress != null;
  const entries = status?.entries ?? [];
  const pullList = entries.filter((e) => e.action === "download" || e.action === "deleteLocal");
  const pushList = entries.filter((e) => e.action === "upload" || e.action === "deleteRemote");
  const conflicts = entries.filter((e) => e.action === "conflict");
  const take = (side: Choice) => conflicts.filter((e) => choices[e.path] === side).map((e) => e.path);
  const pullN = pullList.length + take("remote").length;
  const pushN = pushList.length + take("local").length;

  const start = async (dir: "pull" | "push") => {
    setConfirm(null);
    if (!status) return;
    try {
      jobRef.current = await api.startSync({
        linkId: link.id,
        direction: dir,
        fingerprint: status.fingerprint,
        resolve: take(dir === "pull" ? "remote" : "local"),
      });
      app.notify("info", t("started", { dir: dir === "pull" ? t("pull") : t("push") }));
    } catch (e) {
      app.notify("error", errorMessage(e));
      check();
    }
  };

  const remove = async () => {
    const ok = await ask(t("removeConfirm", { name: link.name }), { title: t("remove"), kind: "warning" });
    if (!ok) return;
    try {
      await api.syncRemoveLink(link.id);
      onRemoved();
    } catch (e) {
      app.notify("error", errorMessage(e));
    }
  };

  return (
    <div className="card sync-card">
      <div className="sync-head">
        <div className="sync-head-text">
          <div className="card-title">{link.name}</div>
          <div className="card-desc selectable">
            {link.local}
            <span className="sync-arrow"> ⇄ </span>
            {link.remote}
          </div>
          <div className="card-desc">
            {t("lastSync")}: {link.lastSync ? formatDate(lang as Lang, link.lastSync) : t("never")}
          </div>
        </div>
        <div className="sync-actions">
          {busyChecking ? (
            <Button appearance="subtle" icon={<Spinner size="tiny" />} onClick={() => api.syncCancel(link.id)}>
              {t("stop")}
            </Button>
          ) : (
            <Button appearance="subtle" icon={<ArrowSync20Regular />} disabled={running} onClick={check}>
              {t("check")}
            </Button>
          )}
          <Button
            appearance={pullN > 0 ? "primary" : "secondary"}
            icon={<ArrowDownload20Regular />}
            disabled={pullN === 0 || busyChecking || running || !!status?.remoteLockedBy}
            onClick={() => setConfirm("pull")}
          >
            {t("pull")}
            {pullN > 0 ? ` (${pullN})` : ""}
          </Button>
          <Button appearance="primary" disabled={planning||running||busyChecking} onClick={()=>inspectSafe(true)}>
            {planning?<Spinner size="tiny"/>:"Safe Sync"}
          </Button>
          <ServerUpdate source={link.local} target={link.remote} />
          <Button
            icon={<ArrowUpload20Regular />}
            disabled={pushN === 0 || busyChecking || running || !!status?.remoteLockedBy}
            onClick={() => setConfirm("push")}
          >
            {de?"Direkt kopieren":"Direct copy"}
            {pushN > 0 ? ` (${pushN})` : ""}
          </Button>
          <Button
            appearance="subtle"
            icon={<Delete20Regular />}
            title={t("remove")}
            aria-label={t("remove")}
            onClick={remove}
          />
        </div>
      </div>

      {progress && <CheckProgress p={progress} />}
      {error && !progress && (
        <MessageBar intent="error" icon={<PlugDisconnected20Regular />}>
          <MessageBarBody>{error}</MessageBarBody>
        </MessageBar>
      )}
      <div className="card-desc">{de?"Laufender FiveM-Server? Safe Sync lässt die aktive Resource bis zum Restart unverändert, braucht aber star-deploy auf dem Server. „Sicher auf Server aktualisieren“ kommt ohne aus und löscht nichts. Direktes Kopieren entfernt auch gelöschte Dateien.":"Live FiveM server? Safe Sync preserves served files until restart but needs star-deploy on the server. “Update server safely” works without it and deletes nothing. Direct copy also removes deleted files."}</div>
      {safe && <div className="card">
        <strong>Safe Sync · {safe.phase==="pending"?(de?"Upload geprüft · Aktivierung ausstehend":"Verified · awaiting activation"):safe.phase|| (de?"Plan geprüft":"Plan verified")}</strong>
        <div>{safe.added.length} {de?"neu":"new"} · {safe.replaced.length} {de?"geändert":"changed"} · {safe.removed.length} {de?"gelöscht":"deleted"}</div>
        <div>{safe.hardlinks?(de?"Dateiaustausch mit Hardlink geprüft":"Hardlink replacement tested"):(de?"Hardlinks nicht bestätigt":"Hardlinks unverified")} · {de?"Nur mit Start-Agent. Keine Live-Aktivierung.":"Requires startup agent. No live activation."}</div>
        <code className="selectable">star-deploy prestart &quot;{link.remote}&quot;</code>
        <details><summary>{de?"Dateien und Verlauf":"Files and history"}</summary>
        {[...safe.added.map(x=>"+ "+x),...safe.replaced.map(x=>"~ "+x),...safe.removed.map(x=>"− "+x),...safe.history].map((x,i)=><div className="selectable" key={i}>{x}</div>)}</details>
        {!["pending","applying","rollingBack"].includes(safe.phase)&&safe.added.length+safe.removed.length+safe.replaced.length>0&&<Button disabled={running||planning} onClick={uploadSafe}>{de?"Für Restart bereitstellen":"Stage for restart"}</Button>}
      </div>}
      {status?.remoteLockedBy && (
        <MessageBar intent="warning">
          <MessageBarBody>{t("lockedBy", { who: status.remoteLockedBy })}</MessageBarBody>
        </MessageBar>
      )}
      {status && !error && (
        <div className="sync-badges">
          {status.pull + status.push + status.conflicts === 0 ? (
            <Badge appearance="tint" color="success">
              {t("inSync")}
            </Badge>
          ) : (
            <>
              {status.pull > 0 && (
                <Badge appearance="tint" color="brand">
                  {t("pullCount", { n: status.pull })}
                </Badge>
              )}
              {status.push > 0 && (
                <Badge appearance="tint" color="informative">
                  {t("pushCount", { n: status.push })}
                </Badge>
              )}
              {status.conflicts > 0 && (
                <Badge appearance="tint" color="danger" icon={<Warning20Regular />}>
                  {t("conflictCount", { n: status.conflicts })}
                </Badge>
              )}
            </>
          )}
        </div>
      )}

      {pullList.length > 0 && <FileGroup title={t("groupPull")} entries={pullList} />}
      {pushList.length > 0 && <FileGroup title={t("groupPush")} entries={pushList} />}
      {conflicts.length > 0 && (
        <ConflictList conflicts={conflicts} choices={choices} setChoices={setChoices} />
      )}

      {confirm && status && (
        <ConfirmDialog
          dir={confirm}
          entries={[
            ...(confirm === "pull" ? pullList : pushList),
            ...conflicts.filter((e) => choices[e.path] === (confirm === "pull" ? "remote" : "local")),
          ]}
          onCancel={() => setConfirm(null)}
          onConfirm={() => start(confirm)}
        />
      )}
    </div>
  );
}

/** Which side was modified later (null: same time within 2 s, or one side missing). */
function newer(e: SyncEntry): "local" | "remote" | null {
  if (!e.local || !e.remote) return null;
  const d = e.local.mtime - e.remote.mtime;
  return Math.abs(d) <= 2000 ? null : d > 0 ? "local" : "remote";
}

const CONFLICT_PAGE = 50;

function ConflictList({
  conflicts,
  choices,
  setChoices,
}: {
  conflicts: SyncEntry[];
  choices: Record<string, Choice>;
  setChoices: (f: (c: Record<string, Choice>) => Record<string, Choice>) => void;
}) {
  const t = useT();
  const [showAll, setShowAll] = useState(false);
  const all = (pick: (e: SyncEntry) => Choice) =>
    setChoices(() => Object.fromEntries(conflicts.map((e) => [e.path, pick(e)])));
  const nl = conflicts.filter((e) => newer(e) === "local").length;
  const nr = conflicts.filter((e) => newer(e) === "remote").length;
  const decided = conflicts.filter((e) => choices[e.path]).length;
  const shown = showAll ? conflicts : conflicts.slice(0, CONFLICT_PAGE);
  return (
    <div className="sync-group">
      <div className="sync-group-title">{t("groupConflict")}</div>
      <div className="muted" style={{ fontSize: 12, marginBottom: 6 }}>
        {t("conflictHint")} {t("newerSummary", { l: nl, r: nr })}
      </div>
      <div className="sync-bulk">
        <Button size="small" onClick={() => all(() => "local")}>
          {t("allLocal")}
        </Button>
        <Button size="small" onClick={() => all(() => "remote")}>
          {t("allRemote")}
        </Button>
        <Button size="small" onClick={() => all((e) => newer(e) ?? "")}>
          {t("allNewer")}
        </Button>
        <Button size="small" appearance="subtle" disabled={decided === 0} onClick={() => all(() => "")}>
          {t("reset")}
        </Button>
        <span className="muted" style={{ fontSize: 12 }}>
          {t("decided", { n: decided, total: conflicts.length })}
        </span>
      </div>
      {shown.map((e) => {
        const nw = newer(e);
        return (
          <div key={e.path} className="sync-conflict">
            <span className="sync-file sync-file-end selectable" title={e.path}>
              <span dir="ltr">{e.path}</span>
            </span>
            <span className="muted sync-sides">
              {t("sides", {
                l: e.local ? formatBytes(e.local.size) : "–",
                r: e.remote ? formatBytes(e.remote.size) : "–",
              })}
              {nw && <span className="sync-newer"> · {nw === "local" ? t("newerLocal") : t("newerRemote")}</span>}
            </span>
            <Select
              size="small"
              value={choices[e.path] ?? ""}
              onChange={(_, d) => setChoices((c) => ({ ...c, [e.path]: d.value as Choice }))}
            >
              <option value="">{t("undecided")}</option>
              <option value="local">{t("keepLocal")}</option>
              <option value="remote">{t("keepRemote")}</option>
            </Select>
          </div>
        );
      })}
      {!showAll && conflicts.length > CONFLICT_PAGE && (
        <Button size="small" appearance="subtle" onClick={() => setShowAll(true)}>
          {t("showAll", { n: conflicts.length })}
        </Button>
      )}
    </div>
  );
}

function SyncHistory() {
  const t = useT();
  const { lang } = useI18n();
  const app = useApp();
  const [items, setItems] = useState<ChangeHistoryEntry[]>([]);
  useEffect(() => {
    api
      .changeHistory()
      .then((h) => setItems(h.filter((x) => (x.kind.startsWith("sync-") || x.kind === "server-update") && x.completed).slice(0, 5)))
      .catch(() => {});
  }, [app.dataVersion]);
  if (items.length === 0) return null;
  const undo = async (h: ChangeHistoryEntry) => {
    if (!(await ask(t("undoConfirm"), { title: h.title, kind: "warning" }))) return;
    try {
      await api.startUndoChange(h.backupDir);
    } catch (e) {
      app.notify("error", errorMessage(e));
    }
  };
  return (
    <div className="sync-group">
      <div className="sync-group-title">{t("history")}</div>
      {items.map((h) => (
        <div key={h.backupDir} className="sync-row">
          <span className="sync-file">
            {h.title} · {formatDate(lang as Lang, h.createdAt)}
          </span>
          <Button size="small" appearance="subtle" onClick={() => undo(h)}>
            {t("undo")}
          </Button>
        </div>
      ))}
    </div>
  );
}

function CheckProgress({ p }: { p: SyncProgress }) {
  const t = useT();
  const compare = (p.phase === "compare" || p.phase === "hash") && p.total > 0;
  const line =
    p.phase === "scanLocal"
      ? t("scanLocal", { n: p.localFiles.toLocaleString() })
      : p.phase === "scanRemote"
        ? t("scanRemote", { n: p.remoteFiles.toLocaleString() })
        : t(p.phase === "hash" ? "hash" : "compare", {
            done: p.done.toLocaleString(),
            total: p.total.toLocaleString(),
          });
  return (
    <div className="sync-progress">
      <div className="sync-progress-line">
        <span>{line}</span>
        {compare && <span className="muted">{Math.floor((p.done / p.total) * 100)} %</span>}
      </div>
      <ProgressBar thickness="medium" value={compare ? p.done / p.total : undefined} />
      {(p.bytesRead > 0 || p.current) && (
        <div className="muted sync-progress-detail">
          {p.bytesRead > 0 && <span>{t("bytesRead", { bytes: formatBytes(p.bytesRead) })}</span>}
          {p.current && (
            <span className="sync-file" title={p.current}>
              {t("reading", { file: p.current })}
            </span>
          )}
        </div>
      )}
    </div>
  );
}

const LIST_MAX = 12;

function label(t: ReturnType<typeof useT>, e: SyncEntry) {
  switch (e.action) {
    case "download":
      return t("download");
    case "deleteLocal":
      return t("deleteLocal");
    case "upload":
      return t("upload");
    case "deleteRemote":
      return t("deleteRemote");
    default:
      return "";
  }
}

function FileGroup({ title, entries }: { title: string; entries: SyncEntry[] }) {
  const t = useT();
  return (
    <div className="sync-group">
      <div className="sync-group-title">{title}</div>
      {entries.slice(0, LIST_MAX).map((e) => (
        <div key={e.path} className="sync-row">
          <span className="sync-file selectable" title={e.path}>
            {e.path}
          </span>
          <span className={`muted ${e.action.startsWith("delete") ? "sync-del" : ""}`}>{label(t, e)}</span>
        </div>
      ))}
      {entries.length > LIST_MAX && <div className="muted">{t("more", { n: entries.length - LIST_MAX })}</div>}
    </div>
  );
}

function ConfirmDialog({
  dir,
  entries,
  onCancel,
  onConfirm,
}: {
  dir: "pull" | "push";
  entries: SyncEntry[];
  onCancel: () => void;
  onConfirm: () => void;
}) {
  const t = useT();
  const {lang}=useI18n();
  const src = (e: SyncEntry) => (dir === "pull" ? e.remote : e.local);
  const copies = entries.filter((e) => src(e));
  const deletes = entries.length - copies.length;
  const bytes = copies.reduce((a, e) => a + (src(e)?.size ?? 0), 0);
  const text = dir === "pull" ? "confirmPull" : "confirmPush";
  return (
    <Dialog open onOpenChange={(_, d) => !d.open && onCancel()}>
      <DialogSurface>
        <DialogBody>
          <DialogTitle>{dir === "pull" ? t("confirmPullTitle") : t("confirmPushTitle")}</DialogTitle>
          <DialogContent className="stack">
            {dir==="push"&&<strong>{lang==="de"?"Nur für inaktive Ziele. Auf laufenden Servern Safe Sync verwenden, sonst können Downloads fehlschlagen.":"Offline targets only. Use Safe Sync on running servers to avoid broken downloads."}</strong>}
            <div>{t(text, { n: copies.length, d: deletes, bytes: formatBytes(bytes) })}</div>
            <div className="sync-confirm-list">
              {entries.map((e) => (
                <div key={e.path} className={src(e) ? "" : "sync-del"}>
                  {src(e) ? "↻ " : "✕ "}
                  {e.path}
                </div>
              ))}
            </div>
            <div className="muted" style={{ fontSize: 12 }}>
              {t("undoHint")}
            </div>
          </DialogContent>
          <DialogActions>
            <Button onClick={onCancel}>{t("cancel")}</Button>
            <Button appearance="primary" onClick={onConfirm}>
              {dir === "pull" ? t("pull") : t("push")}
            </Button>
          </DialogActions>
        </DialogBody>
      </DialogSurface>
    </Dialog>
  );
}

/** Shell-level: toast once per new state when the drive has changes. */
export function useSyncNotifications() {
  const app = useApp();
  const t = useT();
  const seen = useRef<Record<string, string>>({});
  useEffect(() => {
    const un = listen<SyncSummary[]>("sync-status", (ev) => {
      for (const s of ev.payload) {
        const key = s.error ? `err:${s.error}` : s.fingerprint;
        if (seen.current[s.linkId] === key) continue;
        const first = seen.current[s.linkId] === undefined;
        seen.current[s.linkId] = key;
        if (s.error) {
          if (!first) app.notify("warning", t("unreachable"), `${s.name}: ${s.error}`);
        } else if (s.pull > 0) {
          app.notify("info", t("remoteChanged"), t("remoteChangedBody", { name: s.name, n: s.pull }));
        }
      }
    });
    return () => {
      un.then((f) => f());
    };
  }, [app.notify]);
}
