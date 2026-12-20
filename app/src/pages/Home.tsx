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

export function HomePage() {
  const { t, lang } = useI18n();
  const app = useApp();
  const [recent, setRecent] = useState<RecentProject[]>([]);

  const reload = () => api.recentProjects().then(setRecent).catch(() => {});
  useEffect(() => {
    reload();
  }, [app.project?.id]);

  const openPath = async (path: string) => {
    try {
      app.setProject(await api.openProject(path));
      app.bumpData();
      app.navigate("clothing");
    } catch (e) {
      app.notify("error", errorMessage(e));
    }
  };

  const browse = async () => {
    const sel = await open({ directory: true, multiple: false });
    if (typeof sel === "string") openPath(sel);
  };

  const p = app.project;
  return (
    <div className="page">
      <PageTitle>{t("home.welcome")}</PageTitle>
      <QuickButtons />
      <p className="muted" style={{ marginTop: -12, marginBottom: 20 }}>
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
        <Button icon={<FolderOpen24Regular />} onClick={browse}>
          {t("home.openProject")}
        </Button>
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
            <IssueSummary issues={p.issues} />
          </Card>
        </>
      )}

      <div className="section-title">{t("home.recent")}</div>
      {recent.length === 0 && <div className="muted">{t("home.noRecent")}</div>}
      {recent.map((r) => (
        <Card
          key={r.path}
          icon={<History24Regular />}
          title={
            <>
              {r.name}
              {!r.exists && (
                <span style={{ color: tokens.colorPaletteRedForeground1, fontSize: 12, marginLeft: 8 }}>
                  {t("home.missing")}
                </span>
              )}
            </>
          }
          description={
            <>
              <span className="selectable">{r.path}</span> · {formatDate(lang, r.lastOpened)}
            </>
          }
          onClick={r.exists ? () => openPath(r.path) : undefined}
        >
          <Button
            appearance="subtle"
            icon={<Dismiss20Regular />}
            aria-label={t("common.remove")}
            title={t("common.remove")}
            onClick={(e) => {
              e.stopPropagation();
              api.forgetRecent(r.path).then(reload);
            }}
          />
        </Card>
      ))}

      <div className="section-title">{t("home.workflow")}</div>
      <ol className="muted" style={{ margin: 0, paddingLeft: 20, lineHeight: "24px" }}>
        <li>{t("home.step1")}</li>
        <li>{t("home.step2")}</li>
        <li>{t("home.step3")}</li>
        <li>{t("home.step4")}</li>
        <li>{t("home.step5")}</li>
      </ol>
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
