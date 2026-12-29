import { useEffect, useState } from "react";
import { Button, Dialog, DialogActions, DialogBody, DialogContent, DialogSurface, DialogTitle, Field, Input, tokens } from "@fluentui/react-components";
import {
  Add24Regular,
  BoxMultiple24Regular,
  CheckmarkCircle24Regular,
  ClothesHanger24Regular,
  ShoppingBagTag24Regular,
  Color24Regular,
  Dismiss20Regular,
  FolderOpen24Regular,
  History24Regular,
  ImageEdit24Regular,
  Merge24Regular,
  ShieldError24Regular,
} from "@fluentui/react-icons";
import { open } from "@tauri-apps/plugin-dialog";
import { api, errorMessage, ProjectInfo, RecentProject } from "../api";
import { formatDate, useI18n } from "../i18n";
import { useApp } from "../state";
import { QuickButtons } from "../components/QuickPreview";
import { Card, ImportMenu, PageTitle } from "../components/common";
import { CommunityCard } from "../components/Community";

export function HomePage() {
  const { t } = useI18n();
  const app = useApp();
  const [createOpen, setCreateOpen] = useState(!!app.pageParams.create);
  // The page may already be open when "New project" is chosen in the menu bar.
  useEffect(() => { if (app.pageParams.create) setCreateOpen(true); }, [app.pageParams]);
  const p = app.project;
  return (
    <div className="page">
      <PageTitle hint={p ? undefined : t("home.subtitle")}>{p ? p.name : t("home.welcome")}</PageTitle>

      {p ? (
        <div className="next-step"><NextStep p={p} /></div>
      ) : (
        <div className="start-hero">
          <h2>{t("home.heroTitle")}</h2>
          <p className="muted">{t("home.heroText")}</p>
          <Button size="large" appearance="primary" icon={<FolderOpen24Regular />} onClick={() => app.pickPack()}>
            {t("home.openPack")}
          </Button>
          <p className="muted">{t("home.heroSafe")}</p>
        </div>
      )}

      <div className="section-title">{t("home.tasks")}</div>
      <div className="tiles">
        {p && p.items > 0 && (
          <Card
            icon={<ClothesHanger24Regular />}
            title={t("home.taskBrowse")}
            description={t("home.taskBrowseHint", { n: p.items.toLocaleString() })}
            onClick={() => app.navigate("clothing")}
          />
        )}
        {p && p.items > 0 && (
          <Card
            icon={<ShoppingBagTag24Regular />}
            title={t("home.taskShowroom")}
            description={t("home.taskShowroomHint")}
            onClick={() => app.navigate("showroom")}
          />
        )}
        <Card
          icon={<Color24Regular />}
          title={t("home.taskVariants")}
          description={t("home.taskVariantsHint")}
          onClick={() => app.navigate("builder", { mode: "textures" })}
        />
        <Card
          icon={<Merge24Regular />}
          title={t("home.taskMerge")}
          description={t("home.taskMergeHint")}
          onClick={() => app.navigate("builder", { mode: "existing" })}
        />
        <Card
          icon={<BoxMultiple24Regular />}
          title={t("home.taskNew")}
          description={t("home.taskNewHint")}
          onClick={() => app.navigate("builder", { mode: "new" })}
        />
        <Card
          icon={<ImageEdit24Regular />}
          title={t("home.taskTexture")}
          description={t("home.taskTextureHint")}
          onClick={() => app.navigate("studio")}
        />
      </div>

      <RecentProjects />
      <div style={{ display: "flex", gap: 8, flexWrap: "wrap", marginTop: 8 }}>
        {p && (
          <Button icon={<FolderOpen24Regular />} onClick={() => app.pickPack()}>
            {t("home.openOtherPack")}
          </Button>
        )}
        <OpenProjectButton />
        <Button appearance="subtle" icon={<Add24Regular />} onClick={() => setCreateOpen(true)}>
          {t("home.newProject")}
        </Button>
      </div>

      <div className="section-title">{t("home.quickLook")}</div>
      <QuickButtons />

      <div className="section-title">Community</div>
      <CommunityCard />
      <CreateDialog open={createOpen} onClose={() => setCreateOpen(false)} />
    </div>
  );
}

/** The single most useful next action for the open project. */
function NextStep({ p }: { p: ProjectInfo }) {
  const { t } = useI18n();
  const app = useApp();
  const importing = app.jobs.some((j) => j.status === "running" && j.kind === "import");
  if (importing) return <Card icon={<ClothesHanger24Regular />} title={t("home.nextImporting")} description={t("home.nextImportingHint")} />;
  if (p.items === 0)
    return (
      <Card icon={<FolderOpen24Regular />} title={t("home.nextImport")} description={t("home.dropHint")}>
        <ImportMenu primary />
      </Card>
    );
  const errors = p.issues[0] + p.issues[1];
  const tips = p.issues[2] + p.issues[3];
  if (!p.lastValidation || errors + tips > 0)
    return (
      <Card
        icon={<ShieldError24Regular />}
        title={!p.lastValidation ? t("home.nextCheck") : errors > 0 ? t("home.nextErrors", { n: errors.toLocaleString() }) : t("home.nextTips", { n: tips.toLocaleString() })}
        description={t(!p.lastValidation ? "home.nextCheckHint" : errors > 0 ? "home.nextErrorsHint" : "home.nextTipsHint")}
      >
        <Button appearance="primary" onClick={() => app.navigate("validation")}>
          {t("home.nextShow")}
        </Button>
      </Card>
    );
  return <Card icon={<CheckmarkCircle24Regular />} title={t("home.nextOk")} description={t("home.nextOkHint")} />;
}

function CreateDialog({ open: isOpen, onClose }: { open: boolean; onClose: () => void }) {
  const { t } = useI18n();
  const app = useApp();
  const [name, setName] = useState("");
  const [parent, setParent] = useState("");
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (isOpen) setParent(app.settings?.projectsDir ?? app.appInfo?.defaultProjectsDir ?? "");
  }, [isOpen]);

  const submit = async () => {
    setBusy(true);
    try {
      app.setProject(await api.createProject(name.trim(), parent || undefined));
      app.bumpData();
      onClose();
      setName("");
    } catch (e) {
      app.notify("error", errorMessage(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog open={isOpen} onOpenChange={(_, d) => !d.open && onClose()}>
      <DialogSurface>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            if (name.trim()) submit();
          }}
        >
          <DialogBody>
            <DialogTitle>{t("projects.create")}</DialogTitle>
            <DialogContent style={{ display: "flex", flexDirection: "column", gap: 12 }}>
              <Field label={t("projects.nameLabel")} required>
                <Input value={name} onChange={(_, d) => setName(d.value)} autoFocus />
              </Field>
              <Field label={t("projects.location")} hint={t("projects.locationHint")}>
                <div style={{ display: "flex", gap: 8 }}>
                  <Input value={parent} onChange={(_, d) => setParent(d.value)} style={{ flex: 1 }} />
                  <Button
                    onClick={async () => {
                      const sel = await open({ directory: true, defaultPath: parent || undefined });
                      if (typeof sel === "string") setParent(sel);
                    }}
                  >
                    {t("projects.choose")}
                  </Button>
                </div>
              </Field>
            </DialogContent>
            <DialogActions>
              <Button appearance="primary" type="submit" disabled={!name.trim() || busy}>
                {t("common.create")}
              </Button>
              <Button onClick={onClose}>{t("common.cancel")}</Button>
            </DialogActions>
          </DialogBody>
        </form>
      </DialogSurface>
    </Dialog>
  );
}

/** Asks for a project folder and opens it. */
export function useBrowseProject() {
  const { lang } = useI18n();
  const app = useApp();
  return async () => {
    try {
      const path = await open({
        directory: true,
        multiple: false,
        title: lang === "de" ? "STAR-Projekt oder Clothing-Pack auswählen" : "Choose a STAR project or clothing pack",
        defaultPath: app.settings?.projectsDir || app.appInfo?.defaultProjectsDir,
      });
      if (typeof path === "string") await app.openProject(path, true);
    } catch (e) {
      app.notify("error", errorMessage(e));
    }
  };
}

export function OpenProjectButton() {
  const { t } = useI18n();
  const app = useApp();
  const browse = useBrowseProject();
  return <Button icon={<FolderOpen24Regular />} disabled={!!app.openingPath} onClick={browse}>
    {t("home.openProject")}
  </Button>;
}

export function RecentProjects() {
  const app = useApp();
  const { t, lang } = useI18n();
  const [recent, setRecent] = useState<RecentProject[] | null>(null);
  const active = app.project?.path;
  useEffect(() => {
    let current = true;
    api.recentProjects().then(rows => {
      if (current) setRecent(rows);
    }).catch(e => { if (current) app.notify("error", errorMessage(e)); });
    return () => { current = false; };
  }, [active, app.dataVersion]);
  const rows = recent?.filter(r => r.path !== active);
  if (!rows || (!rows.length && active)) return null;
  return <>
    <div className="section-title">{t("home.recent")}</div>
    {!rows.length && <div className="muted">{t("home.noRecent")}</div>}
    {rows.map(r => <div className="card recent-project" key={r.path}>
      <button className="project-target" disabled={!r.exists || !!app.openingPath}
        onClick={() => app.openProject(r.path)}>
        <History24Regular />
        <span className="card-text">
          <strong>{r.name}</strong>
          <span className="card-desc" title={r.path}>{r.path} · {formatDate(lang, r.lastOpened)}</span>
        </span>
        {r.exists ? <span className="open-label">{lang === "de" ? "Öffnen" : "Open"}</span>
          : <span style={{color: tokens.colorPaletteRedForeground1}}>{t("home.missing")}</span>}
      </button>
      <Button appearance="subtle" icon={<Dismiss20Regular />}
        aria-label={t("common.remove") + " · " + r.name} title={t("common.remove")}
        onClick={async () => {
          try {
            await api.forgetRecent(r.path);
            setRecent(prev => prev?.filter(x => x.path !== r.path) ?? null);
          } catch (e) { app.notify("error", errorMessage(e)); }
        }} />
    </div>)}
  </>;
}
