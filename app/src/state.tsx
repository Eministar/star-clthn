import { createContext, ReactNode, useCallback, useContext, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import { ApiError, api, AppInfo, errorMessage, JobInfo, ProjectInfo, Settings } from "./api";

export type PageId =
  | "home"
  | "projects"
  | "clothing"
  | "showroom"
  | "textures"
  | "studio"
  | "outfits"
  | "marketing"
  | "validation"
  | "builder"
  | "integrations"
  | "settings";

export interface Notify {
  (intent: "success" | "error" | "info" | "warning", title: string, body?: string): void;
}

interface AppState {
  appInfo: AppInfo | null;
  settings: Settings | null;
  setSettings: (s: Settings) => Promise<void>;
  project: ProjectInfo | null;
  openingPath: string | null;
  openProject: (path: string, previewPack?: boolean) => Promise<void>;
  refreshProject: () => Promise<void>;
  setProject: (p: ProjectInfo | null) => void;
  page: PageId;
  navigate: (p: PageId, params?: Record<string, any>) => void;
  pageParams: Record<string, any>;
  jobs: JobInfo[];
  /** Incremented whenever project data changed (import, validation, restore). */
  dataVersion: number;
  bumpData: () => void;
  notify: Notify;
  importPaths: (paths: string[]) => Promise<void>;
  pickAndImport: (folders: boolean) => Promise<void>;
  /** Open a clothing pack in its own project: reuses the project that already contains it. */
  openPack: (paths: string[]) => Promise<void>;
  pickPack: () => Promise<void>;
}

/** Project name for a pack: its folder name (never just "stream"). */
function packName(path: string): string {
  const parts = path.split(/[\\/]/).filter(Boolean);
  if (/\.(ydd|ytd|yld|ymt|meta)$/i.test(path)) parts.pop();
  if (parts.length > 1 && parts[parts.length - 1].toLowerCase() === "stream") parts.pop();
  return parts[parts.length - 1] ?? "Pack";
}

const Ctx = createContext<AppState | null>(null);

export function useApp(): AppState {
  const c = useContext(Ctx);
  if (!c) throw new Error("AppState missing");
  return c;
}

export function AppStateProvider({
  children,
  notify,
  onJobFinished,
}: {
  children: ReactNode;
  notify: Notify;
  onJobFinished: (j: JobInfo) => void;
}) {
  const [appInfo, setAppInfo] = useState<AppInfo | null>(null);
  const [settings, setSettingsState] = useState<Settings | null>(null);
  const [project, updateProject] = useState<ProjectInfo | null>(null);
  const [openingPath, setOpeningPath] = useState<string | null>(null);
  const opening = useRef(false);
  const revision = useRef(0);
  const setProject = useCallback((next: ProjectInfo | null) => {
    revision.current++;
    updateProject(next);
  }, []);
  const [page, setPage] = useState<PageId>("home");
  const [pageParams, setPageParams] = useState<Record<string, any>>({});
  const [jobs, setJobs] = useState<JobInfo[]>([]);
  const [dataVersion, setDataVersion] = useState(0);
  const finishedRef = useRef(onJobFinished);
  finishedRef.current = onJobFinished;

  const refreshProject = useCallback(async () => {
    try {
      const requested = ++revision.current;
      const next = await api.projectInfo();
      if (requested === revision.current) updateProject(next);
    } catch (e) {
      notify("error", errorMessage(e));
    }
  }, [notify]);

  useEffect(() => {
    api.appInfo().then(setAppInfo).catch(() => {});
    api.getSettings().then(setSettingsState).catch(() => {});
    refreshProject();
    api.listJobs().then(setJobs).catch(() => {});
    const un = listen<JobInfo>("job-update", (ev) => {
      const j = ev.payload;
      setJobs((prev) => {
        const others = prev.filter((x) => x.id !== j.id);
        return [j, ...others].sort((a, b) => b.id - a.id).slice(0, 20);
      });
      if (j.status !== "running") {
        if (!["thumbnails","streaming"].includes(j.kind)) {
          setDataVersion((v) => v + 1);
          refreshProject();
        }
        finishedRef.current(j);
      }
    });
    // Changes made by an AI assistant through the in-app MCP server.
    let timer: number | undefined;
    const unMcp = listen<string>("mcp-activity", ({payload}) => {
      if (payload === "batch_thumbnails") return;
      window.clearTimeout(timer);
      timer = window.setTimeout(() => {
        setDataVersion((v) => v + 1);
        refreshProject();
        api.getSettings().then(setSettingsState).catch(() => {});
      }, 300);
    });
    const unPreview = listen("preview-assets-changed", () => setDataVersion((v) => v + 1));
    const unProject = listen("preview-project-changed", refreshProject);
    return () => {
      un.then((f) => f());
      unMcp.then((f) => f());
      unPreview.then((f) => f());
      unProject.then((f) => f());
      window.clearTimeout(timer);
    };
  }, [refreshProject]);

  const setSettings = useCallback(
    async (s: Settings) => {
      try {
        setSettingsState(await api.saveSettings(s));
      } catch (e) {
        notify("error", errorMessage(e));
      }
    },
    [notify],
  );

  const navigate = useCallback((p: PageId, params?: Record<string, any>) => {
    setPage(p);
    setPageParams(params ?? {});
  }, []);

  const openProject = useCallback(async (path: string, previewPack = false) => {
    if (opening.current) return;
    if (path === project?.path) {
      navigate("clothing");
      return;
    }
    opening.current = true;
    setOpeningPath(path);
    try {
      const next = await api.openProject(path).catch(async (error) => {
        if (!previewPack || error?.code !== "not_a_project") throw error;
        await api.launchPreview(path);
        return null;
      });
      if (!next) return;
      setProject(next);
      setDataVersion(v => v + 1);
      navigate("clothing");
    } catch (e) {
      notify("error", errorMessage(e));
    } finally {
      opening.current = false;
      setOpeningPath(null);
    }
  }, [project?.path, navigate, notify, setProject]);

  const importPaths = useCallback(
    async (paths: string[]) => {
      if (paths.length === 0) return;
      try {
        await api.startImport(paths);
      } catch (e) {
        notify("error", errorMessage(e));
      }
    },
    [notify],
  );

  const pickAndImport = useCallback(
    async (folders: boolean) => {
      const sel = await open({
        directory: folders,
        multiple: true,
        filters: folders ? undefined : [{ name: "GTA clothing", extensions: ["zip", "ydd", "ytd", "yld", "ymt", "meta"] }],
      });
      if (!sel) return;
      await importPaths(Array.isArray(sel) ? sel : [sel]);
    },
    [importPaths],
  );

  const openPack = useCallback(
    async (paths: string[]) => {
      if (paths.length === 0) return;
      try {
        const name = packName(paths[0]);
        const wanted = paths[0].toLowerCase();
        let opened: ProjectInfo | null = null;
        const recent = await api.recentProjects();
        for (const r of recent.filter((x) => x.exists && (x.name === name || x.name.startsWith(name + " (")))) {
          const p = await api.openProject(r.path).catch(() => null);
          if (p && (await api.listSources()).some((s) => {
            const root = s.rootPath.toLowerCase();
            return root === wanted || root.startsWith(wanted + "\\") || wanted.startsWith(root + "\\");
          })) {
            opened = p;
            break;
          }
        }
        for (let n = 1; !opened; n++) {
          try {
            opened = await api.createProject(n === 1 ? name : `${name} (${n})`, settings?.projectsDir ?? undefined);
          } catch (e) {
            if ((e as ApiError)?.code !== "already_exists" || n >= 50) throw e;
          }
        }
        setProject(opened);
        setDataVersion((v) => v + 1);
        navigate("clothing");
        await api.startImport(paths);
      } catch (e) {
        notify("error", errorMessage(e));
        refreshProject();
      }
    },
    [navigate, notify, refreshProject, settings?.projectsDir],
  );

  const pickPack = useCallback(async () => {
    const sel = await open({ directory: true, multiple: false });
    if (typeof sel === "string") await openPack([sel]);
  }, [openPack]);

  const value: AppState = {
    appInfo,
    settings,
    setSettings,
    project,
    refreshProject,
    openingPath,
    openProject,
    setProject,
    page,
    navigate,
    pageParams,
    jobs,
    dataVersion,
    bumpData: () => setDataVersion((v) => v + 1),
    notify,
    importPaths,
    pickAndImport,
    openPack,
    pickPack,
  };
  return <Ctx.Provider value={value}>{children}</Ctx.Provider>;
}
