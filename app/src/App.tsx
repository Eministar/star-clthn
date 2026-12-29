import { AiLive } from "./pages/AiLive";
import { lazy, ReactElement, Suspense, useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  Dialog, DialogSurface, DialogTitle, Spinner,
  FluentProvider,
  Toast,
  ToastBody,
  Toaster,
  ToastTitle,
  Tooltip,
  useId,
  useToastController,
} from "@fluentui/react-components";
import {
  BoxMultiple24Regular,
  ClothesHanger24Regular,
  Folder24Regular,
  Home24Regular,
  ImageMultiple24Regular,
  Navigation24Regular,
  PanelLeft20Regular,
  PeopleCommunity24Regular,
  Person24Regular,
  QuestionCircle24Regular,
  Bot24Regular,
  Settings24Regular,
  ShoppingBagTag24Regular,
  ShieldError24Regular,
} from "@fluentui/react-icons";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { I18nContext, Key, makeT, resolveLang, useI18n } from "./i18n";
import { buildTheme } from "./theme";
import { QuickPreview, launchPreview } from "./components/QuickPreview";
import { isMac } from "./platform";
import { macStyleHooks } from "./mac/theme";
import { installMenuBar } from "./mac/menu";
import { ToolbarSlot } from "./components/common";
import { AppStateProvider, Notify, PageId, useApp } from "./state";
import { JobsBar } from "./components/JobsBar";
import { useCommunity } from "./components/Community";
import { useUpdateNotifications } from "./components/UpdatePanel";
import { ServerUpdate } from "./components/ServerUpdate";
import { useSyncNotifications } from "./components/SyncPanel";
import { HomePage, useBrowseProject } from "./pages/Home";
import { ProjectsPage } from "./pages/Projects";
import { Tour, tourPending } from "./components/Tour";
import { Commands } from "./components/Commands";
import { OutfitPage } from "./pages/Outfits";
import { ClothingPage } from "./pages/Clothing";
import { TexturesPage } from "./pages/Textures";
import { ValidationPage } from "./pages/Validation";
import { SettingsPage } from "./pages/Settings";
import { DetachedClothingPreview } from "./components/ClothingPreview";
import { BuilderPage } from "./pages/Builder";
import { StudioPage } from "./pages/Studio";
import { IntegrationsPage } from "./pages/Integrations";
import { fixResultText } from "./pages/Fixes";
import { variantResultText } from "./pages/Variants";
import { JobInfo } from "./api";

const MarketingPage = lazy(() => import("./pages/Marketing").then((m) => ({ default: m.MarketingPage })));
const ShowroomPage = lazy(() => import("./pages/Showroom"));

const NAV: { id: PageId; key: Key; icon: ReactElement; footer?: boolean }[] = [
  { id: "home", key: "nav.home", icon: <Home24Regular /> },
  { id: "clothing", key: "nav.clothing", icon: <ClothesHanger24Regular /> },
  { id: "outfits", key: "nav.outfits", icon: <Person24Regular /> },
  { id: "showroom", key: "nav.showroom", icon: <ShoppingBagTag24Regular /> },
  { id: "textures", key: "nav.textures", icon: <ImageMultiple24Regular /> },
  { id: "validation", key: "nav.validation", icon: <ShieldError24Regular /> },
  { id: "builder", key: "nav.builder", icon: <BoxMultiple24Regular /> },
  { id: "projects", key: "nav.projects", icon: <Folder24Regular />, footer: true },
  { id: "integrations", key: "nav.integrations", icon: <Bot24Regular />, footer: true },
  { id: "settings", key: "nav.settings", icon: <Settings24Regular />, footer: true },
];

function useSystemDark(): boolean {
  const q = "(prefers-color-scheme: dark)";
  const [dark, setDark] = useState(() => window.matchMedia(q).matches);
  useEffect(() => {
    const m = window.matchMedia(q);
    const h = () => setDark(m.matches);
    m.addEventListener("change", h);
    return () => m.removeEventListener("change", h);
  }, []);
  return dark;
}

export default function App() {
  const toasterId = useId("toaster");
  const { dispatchToast } = useToastController(toasterId);
  const notify: Notify = useCallback(
    (intent, title, body) =>
      dispatchToast(
        <Toast>
          <ToastTitle>{title}</ToastTitle>
          {body && <ToastBody>{body}</ToastBody>}
        </Toast>,
        { intent, timeout: intent === "error" ? 8000 : 4000 },
      ),
    [dispatchToast],
  );
  const [lastJob, setLastJob] = useState<JobInfo | null>(null);
  return (
    <AppStateProvider notify={notify} onJobFinished={setLastJob}>
      <Themed toasterId={toasterId} lastJob={lastJob} />
    </AppStateProvider>
  );
}

function Themed({ toasterId, lastJob }: { toasterId: string; lastJob: JobInfo | null }) {
  const app = useApp();
  const systemDark = useSystemDark();
  const pref = app.settings?.theme ?? "system";
  const dark = pref === "system" ? systemDark : pref === "dark";
  const theme = useMemo(() => buildTheme(app.appInfo?.accentColor ?? null, dark), [app.appInfo?.accentColor, dark]);
  const lang = resolveLang(app.settings?.language ?? "system");
  const t = useMemo(() => makeT(lang), [lang]);
  const [hash, setHash] = useState(window.location.hash);
  const preview = hash.match(/^#clothing-preview\/([\w-]+)\/(\d+)$/);
  useEffect(() => {
    const changed = () => setHash(window.location.hash);
    window.addEventListener("hashchange", changed);
    return () => window.removeEventListener("hashchange", changed);
  }, []);

  useEffect(() => {
    document.documentElement.dataset.theme = dark ? "dark" : "light";
    document.documentElement.lang = lang;
    document.documentElement.style.setProperty("--accent", theme.colorBrandBackground);
    // Keeps the native title bar / Mica in sync with the chosen theme.
    getCurrentWindow()
      .setTheme(pref === "system" ? null : dark ? "dark" : "light")
      .catch(() => {});
  }, [dark, lang, theme, pref]);

  // Job completion toasts
  useEffect(() => {
    // The server update reports in its own dialog.
    if (!lastJob || lastJob.kind.startsWith("server-")) return;
    const title =
      lastJob.kind === "streaming" ? "Streaming" : lastJob.kind === "thumbnails" ? "PNG" : lastJob.kind === "import"
        ? t("jobs.import")
        : lastJob.kind === "merge"
          ? t("jobs.merge")
          : lastJob.kind === "convert"
            ? t("jobs.convert")
            : lastJob.kind === "fix"
              ? t("jobs.fix")
              : lastJob.kind === "variants"
                ? t("jobs.variants")
                : lastJob.kind === "change"
                  ? t("jobs.change")
                  : t("jobs.validate");
    if (lastJob.status === "completed") {
      let body: string | undefined;
      if (lastJob.kind === "import" && lastJob.result) {
        const r = lastJob.result.import;
        body = t("jobs.importResult", {
          files: r.filesProcessed,
          unchanged: r.filesUnchanged,
          items: r.items,
          issues: lastJob.result.validation?.total ?? 0,
        });
      }
      if (lastJob.kind === "merge" && lastJob.result) {
        const r = lastJob.result;
        body = t("jobs.mergeResult", { items: r.items, files: r.filesWritten, backup: r.backupDir });
      }
      if (lastJob.kind === "convert" && Array.isArray(lastJob.result)) {
        const r = lastJob.result as { error: string | null }[];
        const failed = r.filter((x) => x.error).length;
        body = t("jobs.convertResult", { ok: r.length - failed, failed });
      }
      if (lastJob.kind === "fix" && lastJob.result) body = fixResultText(t, lastJob.result);
      if ((lastJob.kind === "variants" || lastJob.kind === "change") && lastJob.result) body = variantResultText(t, lastJob.result);
      app.notify("success", t("jobs.completed", { title }), body);
    } else if (lastJob.status === "failed") {
      const conflict = lastJob.kind === "thumbnails" && lastJob.error?.match(/(\d+)\/(\d+) PNG · (\d+) PNG already exist$/);
      if (conflict) {
        const [, done, total, skipped] = conflict;
        app.notify("warning", "PNG", lang === "de"
          ? `${done} von ${total} erstellt. ${skipped} vorhandene Dateien übersprungen.`
          : `${done} of ${total} created. Skipped ${skipped} existing files.`);
      } else app.notify("error", t("jobs.failed", { title }), lastJob.error ?? undefined);
    } else if (lastJob.status === "cancelled") {
      app.notify("info", t("jobs.cancelled", { title }));
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [lastJob]);

  return (
    <I18nContext.Provider value={{ t, lang }}>
      <FluentProvider theme={theme} customStyleHooks_unstable={isMac ? macStyleHooks : undefined} style={{ background: "transparent", height: "100%" }}>
        {app.appInfo?.mcpView ? <AiLive /> : app.appInfo?.quickPath ? <QuickPreview path={app.appInfo.quickPath}/> : preview ? <DetachedClothingPreview key={hash} projectId={preview[1]} itemId={Number(preview[2])} /> : <Shell />}
        <Toaster toasterId={toasterId} position={isMac ? "top-end" : "bottom-end"} />
      </FluentProvider>
    </I18nContext.Provider>
  );
}

function Shell() {
  const app = useApp();
  const { t, lang } = useI18n();
  useUpdateNotifications();
  useSyncNotifications();
  const { discord } = useCommunity();
  // One quiet hint on the very first start, never again.
  useEffect(() => {
    if (localStorage.getItem("star.communityHint")) return;
    localStorage.setItem("star.communityHint", "1");
    app.notify("info", t("community.title"), t("community.welcome"));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  const [collapsed, setCollapsed] = useState(() => !isMac && window.innerWidth < 1000);
  const [toolbar, setToolbar] = useState<HTMLElement | null>(null);
  useMenuBar(() => setCollapsed((c) => !c));
  const [dragging, setDragging] = useState(false);
  const [tour, setTour] = useState(tourPending);

  // Native drag & drop of files/folders onto the window → import.
  useEffect(() => {
    const un = getCurrentWebview().onDragDropEvent((ev) => {
      const p = ev.payload;
      if (app.openingPath) { setDragging(false); return; }
      const image = "paths" in p && p.paths.length === 1 && /\.(png|jpe?g|webp)$/i.test(p.paths[0]);
      if (p.type === "enter") setDragging(!(image && document.querySelector(".layer-editor")));
      else if (p.type === "over") return;
      else if (p.type === "leave") setDragging(false);
      else if (p.type === "drop") {
        setDragging(false);
        // The layer editor places a dropped image; it cancels the event when it is open.
        if (image && !window.dispatchEvent(new CustomEvent("star-drop-image", { cancelable: true, detail: {
          path: p.paths[0], x: p.position.x / devicePixelRatio, y: p.position.y / devicePixelRatio,
        } }))) return;
        // The builder takes everything; elsewhere only it can read these archives.
        if (app.page === "builder" || p.paths.some((x) => /\.(rar|7z|rpf|tar|tgz|gz)$/i.test(x))) {
          app.navigate("builder", { add: p.paths });
        } else if (p.paths.length === 1 && /\.(zip|ytd|ydd|yld)$/i.test(p.paths[0])) {
          void launchPreview(p.paths[0]).catch((e) => app.notify("error", String(e)));
        } else if (app.project) app.importPaths(p.paths);
        else app.openPack(p.paths);
      }
    });
    return () => {
      un.then((f) => f());
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [app.project, app.page, app.navigate, app.importPaths, app.openPack, app.openingPath]);

  useEffect(() => {
    const onResize = () => {
      if (!isMac && window.innerWidth < 900) setCollapsed(true);
    };
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, []);

  const errors = app.project ? app.project.issues[0] + app.project.issues[1] : 0;
  const renderItem = (n: (typeof NAV)[number]) => {
    const selected = app.page === n.id || (n.id === "textures" && app.page === "studio") || (n.id === "showroom" && app.page === "marketing");
    const badge = n.id === "validation" && errors > 0;
    const btn = (
      <button
        key={n.id}
        className={"nav-item" + (selected ? " selected" : "")}
        data-page={n.id}
        onClick={() => app.navigate(n.id)}
        aria-current={selected ? "page" : undefined}
      >
        {n.icon}
        {!collapsed && <span>{t(n.key)}</span>}
        {badge && (
          <span className="nav-badge" title={t("nav.errors", { n: errors })}>
            {collapsed ? "" : errors.toLocaleString()}
          </span>
        )}
      </button>
    );
    return collapsed ? (
      <Tooltip key={n.id} content={t(n.key)} relationship="label" positioning="after">
        {btn}
      </Tooltip>
    ) : (
      btn
    );
  };

  return (<>
    <div
      inert={tour}
      className={"shell" + (dragging ? " dropzone-active" : "")}
      data-drop-hint={t("home.dropHint")}
    >
      <Commands pages={[...NAV, { id: "studio", key: "nav.studio" }, { id: "marketing", key: "nav.marketing" }]} />
      <ServerUpdate recovery />
      {!(isMac && collapsed) && <nav className="nav" style={{ width: isMac ? 220 : collapsed ? 48 : 250 }} aria-label="Navigation">
        {isMac ? (
          <div className="mac-titlebar" data-tauri-drag-region />
        ) : (
          <Tooltip content={t("nav.collapse")} relationship="label" positioning="after">
            <button className="nav-item" onClick={() => setCollapsed((c) => !c)} aria-expanded={!collapsed}>
              <Navigation24Regular />
            </button>
          </Tooltip>
        )}
        {NAV.filter((n) => !n.footer).map(renderItem)}
        <div className="nav-spacer" />
        {app.project && <button className={"nav-item active-project" + (app.page === "projects" ? " selected" : "")}
          title={app.project.path} aria-label={t("nav.projects") + ": " + app.project.name}
          onClick={() => app.navigate("projects")}>
          <Folder24Regular />
          {!collapsed && <span><small>{t("nav.projects")}</small><strong>{app.project.name}</strong></span>}
        </button>}
        <button className="nav-item nav-tour" onClick={() => setTour(true)} title={t("tour.open")} aria-label={t("tour.open")}>
          <QuestionCircle24Regular />
          {!collapsed && <span>{t("tour.open")}</span>}
        </button>
        <button className="nav-item" onClick={discord} title="Discord" aria-label="STAR Community · Discord">
          <PeopleCommunity24Regular />
          {!collapsed && <span>Discord</span>}
        </button>
        {NAV.filter((n) => n.footer && !(n.id === "projects" && app.project)).map(renderItem)}
      </nav>}
      <main className="content">
        {isMac && (
          <header className={"mac-toolbar" + (collapsed ? " under-window-buttons" : "")} data-tauri-drag-region>
            <button className="mac-sidebar-toggle" onClick={() => setCollapsed((c) => !c)} aria-expanded={!collapsed}
              aria-label={t("nav.collapse")} title={t("nav.collapse") + " (⌃⌘S)"}>
              <PanelLeft20Regular />
            </button>
            <div className="mac-toolbar-slot" ref={setToolbar} data-tauri-drag-region />
          </header>
        )}
        <JobsBar />
        {/* On macOS the page waits for the toolbar it renders its title into. */}
        {(!isMac || toolbar) && (
          <ToolbarSlot.Provider value={toolbar}>
            <PageView page={app.page} />
          </ToolbarSlot.Provider>
        )}
        {app.openingPath && <Dialog open>
          <DialogSurface>
            <DialogTitle>{lang === "de" ? "Projekt wird geöffnet …" : "Opening project…"}</DialogTitle>
            <div className="toolbar" role="status"><Spinner size="small" />
              <span style={{overflowWrap: "anywhere"}}>{app.openingPath}</span>
            </div>
          </DialogSurface>
        </Dialog>}
      </main>
    </div>
    {tour && <Tour onClose={() => setTour(false)} />}
  </>);
}

/** Native menu bar (macOS only). */
function useMenuBar(toggleSidebar: () => void) {
  const app = useApp();
  const { t, lang } = useI18n();
  const openProject = useBrowseProject();
  const actions = {
    navigate: (page: PageId) => app.navigate(page),
    newProject: () => app.navigate("home", { create: true }),
    openProject: () => void openProject(),
    toggleSidebar,
  };
  // The menu outlives a render, so it calls the latest actions through a ref.
  const latest = useRef(actions);
  latest.current = actions;
  useEffect(() => {
    if (!isMac) return;
    installMenuBar(t, lang, NAV.filter((n) => !n.footer), {
      navigate: (page) => latest.current.navigate(page),
      newProject: () => latest.current.newProject(),
      openProject: () => latest.current.openProject(),
      toggleSidebar: () => latest.current.toggleSidebar(),
    }).catch((e) => console.error("menu bar", e));
  }, [t, lang]);
}

function PageView({ page }: { page: PageId }) {
  switch (page) {
    case "home":
      return <HomePage key="home" />;
    case "projects":
      return <ProjectsPage key="projects" />;
    case "clothing":
      return <ClothingPage key="clothing" />;
    case "showroom":
      return <Suspense><ShowroomPage key="showroom" /></Suspense>;
    case "textures":
      return <TexturesPage key="textures" />;
    case "validation":
      return <ValidationPage key="validation" />;
    case "settings":
      return <SettingsPage key="settings" />;
    case "studio":
      return <StudioPage key="studio" />;
    case "outfits": return <OutfitPage />;
    case "marketing":
      return <Suspense fallback={<Spinner />}><MarketingPage /></Suspense>;
    case "builder":
      return <BuilderPage />;
    case "integrations":
      return <IntegrationsPage key="integrations" />;
  }
}
