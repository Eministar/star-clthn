import { useEffect, useState } from "react";
import {
  Button,
  Dialog,
  DialogActions,
  DialogBody,
  DialogContent,
  DialogSurface,
  DialogTitle,
  Field,
  Input,
} from "@fluentui/react-components";
import {
  ArrowSync20Regular,
  Copy24Regular,
  Database24Regular,
  Delete20Regular,
  FolderOpen24Regular,
  History20Regular,
  Rename24Regular,
  Save24Regular,
} from "@fluentui/react-icons";
import { ask } from "@tauri-apps/plugin-dialog";
import { api, BackupInfo, errorMessage, formatBytes, SourceRow } from "../api";
import { formatDate, useI18n } from "../i18n";
import { useApp } from "../state";
import { Card, ImportMenu, NoProject, PageTitle } from "../components/common";
import { ServerUpdate } from "../components/ServerUpdate";
import { SyncPanel } from "../components/SyncPanel";

export function ProjectsPage() {
  const { t, lang } = useI18n();
  const app = useApp();
  const [renameOpen, setRenameOpen] = useState(false);
  const [sources, setSources] = useState<SourceRow[]>([]);
  const [backups, setBackups] = useState<BackupInfo[]>([]);
  const p = app.project;

  const reload = () => {
    if (!p) return;
    api.listSources().then(setSources).catch((e) => app.notify("error", errorMessage(e)));
    api.listBackups().then(setBackups).catch(() => {});
  };
  useEffect(reload, [p?.id, app.dataVersion]);

  const guard = async (f: () => Promise<unknown>) => {
    try {
      await f();
    } catch (e) {
      app.notify("error", errorMessage(e));
    }
  };

  return (
    <div className="page">
      <PageTitle hint={t("projects.hint")} actions={<ServerUpdate />}>{t("projects.title")}</PageTitle>

      {!p && <NoProject />}

      {p && (
        <>
          <Card icon={<Database24Regular />} title={p.name} description={<span className="selectable">{p.path}</span>} />
          <div style={{ display: "flex", gap: 8, flexWrap: "wrap", margin: "12px 0" }}>
            <Button icon={<FolderOpen24Regular />} onClick={() => guard(() => api.openFolder(p.path))}>
              {t("common.showInExplorer")}
            </Button>
            <Button icon={<Rename24Regular />} onClick={() => setRenameOpen(true)}>
              {t("common.rename")}
            </Button>
            <Button
              icon={<Copy24Regular />}
              onClick={() =>
                guard(async () => {
                  const path = await api.duplicateProject(t("projects.duplicateName", { name: p.name }));
                  app.notify("success", t("projects.duplicated", { path }));
                })
              }
            >
              {t("common.duplicate")}
            </Button>
            <Button
              appearance="subtle"
              onClick={() =>
                guard(async () => {
                  await api.closeProject();
                  app.setProject(null);
                  app.navigate("home");
                })
              }
            >
              {t("projects.close")}
            </Button>
          </div>

          <div className="section-title section-row">
            {t("projects.resources")}
            <ImportMenu />
          </div>
          {sources.length === 0 && <div className="muted">{t("projects.noResources")}</div>}
          {sources.map((s) => (
            <Card
              key={s.id}
              title={s.resourceName}
              description={
                <>
                  <span className="selectable">{s.rootPath}</span>
                  <br />
                  {s.items.toLocaleString()} {t("projects.items")} · {s.files.toLocaleString()} {t("projects.files")} ·{" "}
                  {formatBytes(s.bytes)} · {t("projects.manifest")}:{" "}
                  {s.manifestKind === "none" ? t("projects.manifestNone") : s.manifestKind}
                </>
              }
            >
              <Button
                appearance="subtle"
                icon={<ArrowSync20Regular />}
                title={t("projects.reimport")}
                aria-label={t("projects.reimport")}
                onClick={() => app.importPaths([s.rootPath])}
              />
              <Button
                appearance="subtle"
                icon={<Delete20Regular />}
                title={t("projects.removeResource")}
                aria-label={t("projects.removeResource")}
                onClick={async () => {
                  const ok = await ask(t("projects.removeResourceConfirm", { name: s.resourceName }), {
                    title: t("projects.removeResource"),
                    kind: "warning",
                  });
                  if (!ok) return;
                  guard(async () => {
                    await api.removeSource(s.id);
                    await app.refreshProject();
                    app.bumpData();
                  });
                }}
              />
            </Card>
          ))}

          <SyncPanel sources={sources} />

          <div className="section-title">{t("projects.backups")}</div>
          <div className="muted" style={{ fontSize: 12, marginBottom: 8 }}>
            {t("projects.backupsHint")}
          </div>
          <Button
            icon={<Save24Regular />}
            style={{ marginBottom: 8 }}
            onClick={() =>
              guard(async () => {
                await api.createBackup();
                setBackups(await api.listBackups());
              })
            }
          >
            {t("projects.createBackup")}
          </Button>
          {backups.length === 0 && <div className="muted">{t("projects.noBackups")}</div>}
          {backups.map((b) => (
            <Card
              key={b.fileName}
              icon={<History20Regular />}
              title={formatDate(lang, b.createdAt)}
              description={`${b.reason} · ${formatBytes(b.bytes)}`}
            >
              <Button
                onClick={async () => {
                  const ok = await ask(t("projects.restoreConfirm", { date: formatDate(lang, b.createdAt) }), {
                    title: t("projects.restore"),
                    kind: "warning",
                  });
                  if (!ok) return;
                  guard(async () => {
                    app.setProject(await api.restoreBackup(b.fileName));
                    app.bumpData();
                    setBackups(await api.listBackups());
                  });
                }}
              >
                {t("projects.restore")}
              </Button>
            </Card>
          ))}

          <details style={{ marginTop: 24 }}>
            <summary className="muted">{t("projects.info")}</summary>
          <div className="card stack">
            <div className="kv selectable">
              <span>{t("projects.items")}</span>
              <span>{p.items.toLocaleString()}</span>
              <span>{t("projects.drawables")}</span>
              <span>{p.drawableFiles.toLocaleString()}</span>
              <span>{t("projects.textures")}</span>
              <span>{p.textureFiles.toLocaleString()}</span>
              <span>{t("projects.files")}</span>
              <span>{p.files.toLocaleString()}</span>
              <span>{t("projects.size")}</span>
              <span>{formatBytes(p.indexedBytes)}</span>
              <span>{t("projects.db")}</span>
              <span>{formatBytes(p.databaseBytes)}</span>
              <span>{t("projects.created")}</span>
              <span>{formatDate(lang, p.createdAt)}</span>
              <span>{t("projects.lastImport")}</span>
              <span>{formatDate(lang, p.lastImport)}</span>
              <span>{t("projects.lastValidation")}</span>
              <span>{formatDate(lang, p.lastValidation)}</span>
            </div>
            <div className="card-desc" style={{ marginTop: 8 }}>
              {t("projects.autosave")}
            </div>
          </div>
          </details>
        </>
      )}

      {p && <RenameDialog open={renameOpen} current={p.name} onClose={() => setRenameOpen(false)} />}
    </div>
  );
}

function RenameDialog({ open: isOpen, current, onClose }: { open: boolean; current: string; onClose: () => void }) {
  const { t } = useI18n();
  const app = useApp();
  const [name, setName] = useState(current);
  useEffect(() => setName(current), [current, isOpen]);
  return (
    <Dialog open={isOpen} onOpenChange={(_, d) => !d.open && onClose()}>
      <DialogSurface>
        <form
          onSubmit={async (e) => {
            e.preventDefault();
            try {
              app.setProject(await api.renameProject(name));
              onClose();
            } catch (err) {
              app.notify("error", errorMessage(err));
            }
          }}
        >
          <DialogBody>
            <DialogTitle>{t("common.rename")}</DialogTitle>
            <DialogContent>
              <Field label={t("projects.nameLabel")}>
                <Input value={name} onChange={(_, d) => setName(d.value)} autoFocus />
              </Field>
            </DialogContent>
            <DialogActions>
              <Button appearance="primary" type="submit" disabled={!name.trim()}>
                {t("common.save")}
              </Button>
              <Button onClick={onClose}>{t("common.cancel")}</Button>
            </DialogActions>
          </DialogBody>
        </form>
      </DialogSurface>
    </Dialog>
  );
}
