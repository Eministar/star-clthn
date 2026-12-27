import { useEffect, useState } from "react";
import { Button, Menu, MenuItem, MenuList, MenuPopover, MenuTrigger, tokens } from "@fluentui/react-components";
import {
  Add24Regular,
  ArrowImport24Regular,
  Dismiss20Regular,
  Folder24Regular,
  FolderOpen24Regular,
  History24Regular,
} from "@fluentui/react-icons";
import { open } from "@tauri-apps/plugin-dialog";
import { api, errorMessage, formatBytes, RecentProject } from "../api";
import { formatDate, useI18n } from "../i18n";
import { useApp } from "../state";
import { QuickButtons } from "../components/QuickPreview";
import { Card, PageTitle } from "../components/common";
import { CommunityCard } from "../components/Community";

export function HomePage() {
  const { t } = useI18n();
  const app = useApp();
  const p = app.project;
  return (
    <div className="page">
      <PageTitle>{t("home.welcome")}</PageTitle>
      <QuickButtons />
      <p className="muted page-subtitle">
        {t("home.subtitle")}
      </p>

      <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
        {p ? (
          <Menu>
            <MenuTrigger disableButtonEnhancement>
              <Button appearance="primary" icon={<ArrowImport24Regular />}>
                {t("home.import")}
              </Button>
            </MenuTrigger>
            <MenuPopover>
              <MenuList>
                <MenuItem onClick={() => app.pickAndImport(true)}>{t("home.importFolder")}</MenuItem>
                <MenuItem onClick={() => app.pickAndImport(false)}>{t("home.importFiles")}</MenuItem>
              </MenuList>
            </MenuPopover>
          </Menu>
        ) : (
          <Button appearance="primary" icon={<Add24Regular />} onClick={() => app.navigate("projects", { create: true })}>
            {t("home.newProject")}
          </Button>
        )}
        {p && (
          <Button icon={<Add24Regular />} onClick={() => app.navigate("projects", { create: true })}>
            {t("home.newProject")}
          </Button>
        )}
        <OpenProjectButton />
      </div>

      {p && (
        <>
          <div className="section-title">{t("home.current")}</div>
          <Card
            icon={<Folder24Regular />}
            title={p.name}
            description={`${p.items.toLocaleString()} ${t("projects.items")} · ${p.files.toLocaleString()} ${t(
              "projects.files",
            )} · ${formatBytes(p.indexedBytes)}`}
            onClick={() => app.navigate("clothing")}
          >
            <Button appearance="primary">{t("nav.clothing")}</Button>
            <IssueSummary issues={p.issues} />
          </Card>
        </>
      )}

      <RecentProjects />

      <div className="section-title">{t("home.workflow")}</div>
      <ol className="muted" style={{ margin: 0, paddingLeft: 20, lineHeight: "24px" }}>
        <li>{t("home.step1")}</li>
        <li>{t("home.step2")}</li>
        <li>{t("home.step3")}</li>
        <li>{t("home.step4")}</li>
        <li>{t("home.step5")}</li>
      </ol>

      <div className="section-title">Community</div>
      <CommunityCard />
    </div>
  );
}

export function IssueSummary({ issues }: { issues: number[] }) {
  const { t } = useI18n();
  const colors = [
    tokens.colorPaletteRedBackground3,
    tokens.colorPaletteRedForeground3,
    tokens.colorPaletteMarigoldBackground3,
    tokens.colorBrandBackground,
    tokens.colorNeutralForeground3,
  ];
  return (
    <div style={{ display: "flex", gap: 12, fontSize: 12 }}>
      {issues.slice(0, 4).map((n, i) =>
        n > 0 ? (
          <span key={i} style={{ display: "inline-flex", alignItems: "center", gap: 4 }} title={t(`validation.severity.${i}` as any)}>
            <span className="sev-dot" style={{ background: colors[i] }} />
            {n.toLocaleString()}
          </span>
        ) : null,
      )}
    </div>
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
