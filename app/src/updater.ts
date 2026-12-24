// Auto-update API and texts. Kept in its own module so the updater stays
// independent of other feature work (own strings instead of the shared i18n table).
import { invoke } from "@tauri-apps/api/core";
import type { Lang } from "./i18n";

export interface UpdatePrefs {
  candidates: boolean;
  autoCheck: boolean;
  autoInstall: boolean;
  lastCheck: string | null;
}

export interface AvailableUpdate {
  version: string;
  date: string | null;
  notes: string | null;
}

export interface UpdateStatus {
  currentVersion: string;
  catalog: boolean;
  /** Ending of the signed update package for this system. */
  packageSuffix: string;
  configured: boolean;
  endpoint: string | null;
  prefs: UpdatePrefs;
  available: AvailableUpdate | null;
  busy: boolean;
}

export interface UpdateError {
  code: string;
  message: string;
}

export interface UpdateProgress {
  downloaded: number;
  total: number | null;
  phase: "download" | "verify" | "install";
}

export const updaterApi = {
  versions: () => invoke<string[]>("update_versions"),
  channel: (candidates:boolean) => invoke<UpdateStatus>("update_channel",{candidates}),
  switchTo: (target:string, save:string|null) => invoke<void>("update_switch",{target,save}),
  status: () => invoke<UpdateStatus>("update_status"),
  check: () => invoke<UpdateStatus>("update_check"),
  install: () => invoke<void>("update_install"),
  setPrefs: (autoCheck: boolean, autoInstall: boolean) => invoke<UpdatePrefs>("update_set_prefs", { autoCheck, autoInstall }),
};

export function asUpdateError(e: unknown): UpdateError {
  if (e && typeof e === "object" && "code" in e && "message" in e) return e as UpdateError;
  return { code: "other", message: String(e) };
}

const de = {
  title: "Updates",
  upToDate: "Du bist auf dem neuesten Stand",
  available: "Update verfügbar: Version {v}",
  checking: "Suche nach Updates …",
  downloading: "Wird heruntergeladen … {p}",
  verifying: "Signatur wird geprüft …",
  installing: "Wird installiert – die App startet gleich neu …",
  notChecked: "Noch nicht nach Updates gesucht",
  lastCheck: "Zuletzt gesucht: {t}",
  current: "Installierte Version {v}",
  check: "Nach Updates suchen",
  install: "Herunterladen und installieren",
  retry: "Erneut versuchen",
  notes: "Neuerungen in {v}",
  released: "Veröffentlicht am {d}",
  autoCheck: "Beim Start nach Updates suchen",
  autoCheckHint: "Prüft kurz nach dem Start, ob eine neue Version auf GitHub veröffentlicht wurde.",
  autoInstall: "Updates automatisch installieren",
  autoInstallHint: "Gefundene Updates werden ohne Nachfrage installiert und die App startet neu – nur, wenn keine Aufgabe läuft.",
  notConfigured: "Dieser Build hat keine Update-Quelle",
  notConfiguredHint: "Lokal gebaute Versionen suchen nicht nach Updates. Offizielle Builds aus GitHub Actions enthalten die Update-Quelle.",
  confirm: "Version {v} wird heruntergeladen, geprüft und installiert. Die App wird dabei beendet und neu gestartet. Projekte, Einstellungen und Datenbanken bleiben erhalten. Fortfahren?",
  toastAvailable: "Update auf Version {v} verfügbar",
  toastOpen: "Unter Einstellungen → Updates installieren.",
  dataSafe: "Projekte, Einstellungen und Datenbanken liegen im Datenordner und bleiben bei Updates unverändert.",
  signed: "Updates werden nur installiert, wenn ihre Signatur zum Schlüssel dieser App passt.",
  error: {
    network: "Keine Verbindung zum Update-Server. Internetverbindung prüfen und erneut versuchen.",
    signature: "Die Signatur des Updates ist ungültig. Das Update wurde aus Sicherheitsgründen nicht installiert.",
    noRelease: "Auf GitHub wurde noch keine Version mit Update-Daten veröffentlicht.",
    noTarget: "Das veröffentlichte Update enthält kein Paket für dieses System.",
    badManifest: "Die Update-Beschreibung (latest.json) ist fehlerhaft.",
    io: "Das Update konnte nicht gespeichert oder gestartet werden (Speicherplatz, Virenscanner oder Rechte prüfen).",
    insecure: "Die Update-Quelle verwendet keine verschlüsselte Verbindung und wurde abgelehnt.",
    busy: "Es läuft bereits eine Update-Prüfung oder Installation.",
    jobsRunning: "Es laufen noch Aufgaben (z. B. Import oder Build). Bitte warten, bis sie fertig sind.",
    noUpdate: "Kein Update vorgemerkt. Bitte zuerst nach Updates suchen.",
    notConfigured: "Dieser Build hat keine Update-Quelle.",
    other: "Das Update ist fehlgeschlagen.",
  } as Record<string, string>,
  details: "Technische Details",
};

const en: typeof de = {
  title: "Updates",
  upToDate: "You're up to date",
  available: "Update available: version {v}",
  checking: "Checking for updates …",
  downloading: "Downloading … {p}",
  verifying: "Verifying signature …",
  installing: "Installing – the app will restart shortly …",
  notChecked: "Not checked for updates yet",
  lastCheck: "Last checked: {t}",
  current: "Installed version {v}",
  check: "Check for updates",
  install: "Download and install",
  retry: "Try again",
  notes: "What's new in {v}",
  released: "Released on {d}",
  autoCheck: "Check for updates at startup",
  autoCheckHint: "Checks shortly after start whether a new version was published on GitHub.",
  autoInstall: "Install updates automatically",
  autoInstallHint: "Found updates are installed without asking and the app restarts – only when no task is running.",
  notConfigured: "This build has no update source",
  notConfiguredHint: "Locally built versions don't check for updates. Official builds from GitHub Actions include the update source.",
  confirm: "Version {v} will be downloaded, verified and installed. The app will close and restart. Projects, settings and databases are kept. Continue?",
  toastAvailable: "Update to version {v} available",
  toastOpen: "Install it under Settings → Updates.",
  dataSafe: "Projects, settings and databases live in the data folder and are not changed by updates.",
  signed: "Updates are only installed if their signature matches this app's key.",
  error: {
    network: "Can't reach the update server. Check the internet connection and try again.",
    signature: "The update's signature is invalid. For security the update was not installed.",
    noRelease: "No version with update data has been published on GitHub yet.",
    noTarget: "The published update contains no package for this system.",
    badManifest: "The update description (latest.json) is invalid.",
    io: "The update could not be saved or started (check disk space, antivirus or permissions).",
    insecure: "The update source does not use an encrypted connection and was rejected.",
    busy: "An update check or installation is already running.",
    jobsRunning: "Tasks are still running (e.g. import or build). Please wait until they finish.",
    noUpdate: "No update pending. Check for updates first.",
    notConfigured: "This build has no update source.",
    other: "The update failed.",
  },
  details: "Technical details",
};

export type UpdateText = Exclude<keyof typeof de, "error">;

export function updateT(lang: Lang) {
  const d = lang === "de" ? de : en;
  return {
    t: (k: UpdateText, vars?: Record<string, string | number>) => {
      let s = d[k] as string;
      if (vars) for (const [key, v] of Object.entries(vars)) s = s.split(`{${key}}`).join(String(v));
      return s;
    },
    err: (e: UpdateError) => d.error[e.code] ?? d.error.other,
  };
}
