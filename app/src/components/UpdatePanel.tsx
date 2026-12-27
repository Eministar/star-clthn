import { ReactNode, useCallback, useEffect, useState } from "react";
import { Button, Select, ProgressBar, Spinner, Switch, tokens } from "@fluentui/react-components";
import {
  ArrowDownload24Regular,
  ArrowSync24Regular,
  CheckmarkCircle48Filled,
  ArrowSyncCircle48Regular,
  ErrorCircle48Filled,
  ShieldCheckmark20Regular,
  ArrowCircleDown48Filled,
  Info20Regular,
} from "@fluentui/react-icons";
import { listen } from "@tauri-apps/api/event";
import { ask } from "@tauri-apps/plugin-dialog";
import { save } from "../api";
import { formatDate, Lang, useI18n } from "../i18n";
import { useApp } from "../state";
import { asUpdateError, UpdateError, UpdateProgress, UpdateStatus, updaterApi, updateT } from "../updater";
import { Card } from "./common";

function fmtMB(n: number) {
  return `${(n / 1024 / 1024).toFixed(1)} MB`;
}

/** Windows-Update-like section at the top of the settings page. */
export function UpdatePanel() {
  const { lang } = useI18n();
  const { t, err } = updateT(lang);
  const [st, setSt] = useState<UpdateStatus | null>(null);
  const [checking, setChecking] = useState(false);
  const [progress, setProgress] = useState<UpdateProgress | null>(null);
  const [error, setError] = useState<UpdateError | null>(null);
  const [versions,list] = useState<string[]>([]);
  const [target,select] = useState("");
  const [loading,load] = useState(false);
  const de = lang === "de";
  const app = useApp();
  const [showDetails, setShowDetails] = useState(false);

  const refresh = useCallback(() => updaterApi.status().then(setSt).catch(() => {}), []);
  useEffect(() => {
    refresh();
    const subs = [
      listen<UpdateProgress>("update-progress", (e) => setProgress(e.payload)),
      listen<UpdateStatus>("update-status", (e) => setSt(e.payload)),
      listen<UpdateError>("update-error", (e) => setError(e.payload)),
    ];
    return () => subs.forEach((u) => u.then((f) => f()));
  }, [refresh]);

  const check = async () => {
    setError(null);
    setChecking(true);
    try {
      setSt(await updaterApi.check());
    } catch (e) {
      setError(asUpdateError(e));
      refresh();
    } finally {
      setChecking(false);
    }
  };

  const install = async () => {
    if (!st?.available) return;
    const ok = await ask(t("confirm", { v: st.available.version }), { title: t("title"), kind: "info" });
    if (!ok) return;
    setError(null);
    setProgress({ downloaded: 0, total: null, phase: "download" });
    try {
      await updaterApi.install(); // on success the app restarts
    } catch (e) {
      setProgress(null);
      setError(asUpdateError(e));
      refresh();
    }
  };

  const setPrefs = async (autoCheck: boolean, autoInstall: boolean) => {
    try {
      await updaterApi.setPrefs(autoCheck, autoInstall);
      refresh();
    } catch (e) {
      setError(asUpdateError(e));
    }
  };

  if (!st) return null;
  const busy = loading || checking || !!progress || st.busy;
  const catalog = async (candidates?:boolean) => {
    load(true);setError(null);
    try {
      if(candidates!==undefined) setSt(await updaterApi.channel(candidates));
      const rows=await updaterApi.versions();
      list(rows);
      select(rows.find(v=>v!==st.currentVersion && ((candidates??st.prefs.candidates)===v.includes("-rc.")))??rows[0]);
    } catch(e) {setError(asUpdateError(e));}
    finally {load(false)}
  };
  const change = async (installer:boolean) => {
    if(!target) return;
    try {
      let file:string|null=null;
      if(installer){
        file=await save({defaultPath:"STAR.Clothing.Manager_"+target+st.packageSuffix,filters:[{name:"Installer",extensions:[st.packageSuffix.split(".").pop()!]}]});
        if(!file)return;
      } else {
        const warning=de ?
          "Speichere deine Arbeit und sichere deine Projekte. Ältere Versionen können neuere Daten eventuell nicht öffnen und haben keinen Versionswechsler. Bei einem Downgrade wird die automatische Installation deaktiviert." :
          "Save your work and back up your projects. Older versions may be unable to read newer data and lack the version switcher. Downgrading disables automatic installation.";
        if(!await ask(warning,{title:st.currentVersion+" → "+target,kind:"warning"}))return;
      }
      setError(null);
      setProgress({downloaded:0,total:null,phase:"download"});
      await updaterApi.switchTo(target,file);
      if(file)app.notify("success",de?"Signierter Installer gespeichert":"Signed installer saved",file);
    } catch(e){setError(asUpdateError(e));}
    finally{setProgress(null);refresh();}
  };
  const av = st.available;

  let icon: ReactNode;
  let headline: string;
  let sub: string;
  if (!st.configured) {
    icon = <Info20Regular style={{ fontSize: 48, color: tokens.colorNeutralForeground3 }} />;
    headline = t("notConfigured");
    sub = t("notConfiguredHint");
  } else if (progress) {
    icon = <ArrowCircleDown48Filled style={{ color: tokens.colorBrandForeground1 }} />;
    headline = av ? t("available", { v: av.version }) : t("title");
    sub =
      progress.phase === "download"
        ? t("downloading", {
            p: progress.total ? `${Math.round((progress.downloaded / progress.total) * 100)} % (${fmtMB(progress.downloaded)} / ${fmtMB(progress.total)})` : fmtMB(progress.downloaded),
          })
        : progress.phase === "verify"
          ? t("verifying")
          : t("installing");
  } else if (checking) {
    icon = <ArrowSyncCircle48Regular className="spin" style={{ color: tokens.colorBrandForeground1 }} />;
    headline = t("checking");
    sub = st.prefs.lastCheck ? t("lastCheck", { t: formatDate(lang as Lang, st.prefs.lastCheck) }) : t("notChecked");
  } else if (error) {
    icon = <ErrorCircle48Filled style={{ color: tokens.colorPaletteRedForeground1 }} />;
    headline = err(error);
    sub = st.prefs.lastCheck ? t("lastCheck", { t: formatDate(lang as Lang, st.prefs.lastCheck) }) : t("notChecked");
  } else if (av) {
    icon = <ArrowCircleDown48Filled style={{ color: tokens.colorBrandForeground1 }} />;
    headline = t("available", { v: av.version });
    sub = av.date ? t("released", { d: formatDate(lang as Lang, av.date) }) : t("current", { v: st.currentVersion });
  } else if (st.prefs.lastCheck) {
    icon = <CheckmarkCircle48Filled style={{ color: tokens.colorPaletteGreenForeground1 }} />;
    headline = t("upToDate");
    sub = t("lastCheck", { t: formatDate(lang as Lang, st.prefs.lastCheck) });
  } else {
    icon = <ArrowSyncCircle48Regular style={{ color: tokens.colorNeutralForeground3 }} />;
    headline = t("notChecked");
    sub = t("current", { v: st.currentVersion });
  }

  const pct = progress?.total ? progress.downloaded / progress.total : undefined;

  return (
    <>
      <div className="section-title" style={{ marginTop: 0 }}>
        {t("title")}
      </div>
      <div className="card update-hero">
        <span className="update-icon">{icon}</span>
        <div className="card-text" style={{ gap: 2 }}>
          <span className="update-headline">{headline}</span>
          <span className="card-desc">{sub}</span>
          <span className="card-desc">{t("current", { v: st.currentVersion })}</span>
        </div>
        {st.configured && (
          <div className="update-actions">
            {av && !progress ? (
              <Button appearance="primary" icon={<ArrowDownload24Regular />} onClick={install} disabled={busy}>
                {error ? t("retry") : t("install")}
              </Button>
            ) : (
              <Button
                appearance={error ? "primary" : "secondary"}
                icon={checking ? <Spinner size="tiny" /> : <ArrowSync24Regular />}
                onClick={check}
                disabled={busy}
              >
                {error ? t("retry") : t("check")}
              </Button>
            )}
          </div>
        )}
      </div>
      {progress && (
        <div className="card" style={{ display: "block" }}>
          <ProgressBar value={progress.phase === "download" ? pct : undefined} thickness="large" />
        </div>
      )}
      {error && (
        <div className="card stack" style={{ alignItems: "stretch" }}>
          <Button appearance="transparent" size="small" style={{ alignSelf: "flex-start" }} onClick={() => setShowDetails((s) => !s)}>
            {t("details")}
          </Button>
          {showDetails && <span className="card-desc mono selectable wrap">{`${error.code}: ${error.message}`}</span>}
        </div>
      )}
      {st.catalog && <div className="card stack" style={{alignItems:"stretch",gap:10}}>
        <div className="toolbar" style={{flexWrap:"wrap"}}>
          <strong>{de?"Updatekanal":"Update channel"}</strong>
          <Select aria-label={de?"Updatekanal":"Update channel"} disabled={busy} value={st.prefs.candidates?"rc":"stable"} onChange={e=>catalog(e.target.value==="rc")}>
            <option value="stable">{de?"Stabil":"Stable"}</option>
            <option value="rc">{de?"Stabil und Release Candidates":"Stable and release candidates"}</option>
          </Select>
          <Button disabled={busy} onClick={()=>catalog()}>{de?"Versionen laden":"Load versions"}</Button>
        </div>
        <span className="muted">{de?"Der Kanal gilt für Update-Prüfungen. Ein Wechsel deaktiviert die automatische Installation. Manuell sind beide Kanäle verfügbar.":"The channel affects update checks. Changing it disables automatic installation. Both channels are available manually."}</span>
        {versions.length>0 && <div className="toolbar" style={{flexWrap:"wrap"}}>
          <Select aria-label={de?"Zielversion":"Target version"} disabled={busy} value={target} onChange={e=>select(e.target.value)}>
            {versions.map(v=><option key={v} value={v}>{v} · {v.includes("-rc.")?"RC":de?"Stabil":"Stable"}{v===st.currentVersion?(de?" (installiert)":" (installed)"):""}</option>)}
          </Select>
          <Button appearance="primary" disabled={busy||!target||target===st.currentVersion} onClick={()=>change(false)}>{de?"Version wechseln":"Switch version"}</Button>
          <Button disabled={busy||!target} onClick={()=>change(true)}>{de?"Installer speichern…":"Save installer…"}</Button>
        </div>}
      </div>}
      {av?.notes && (
        <details className="card update-notes" open>
          <summary>{t("notes", { v: av.version })}</summary>
          <ReleaseNotes text={av.notes} />
        </details>
      )}
      {st.configured && (
        <>
          <Card icon={<ArrowSync24Regular />} title={t("autoCheck")} description={t("autoCheckHint")}>
            <Switch checked={st.prefs.autoCheck} onChange={(_, d) => setPrefs(d.checked, st.prefs.autoInstall)} aria-label={t("autoCheck")} />
          </Card>
          <Card icon={<ArrowDownload24Regular />} title={t("autoInstall")} description={t("autoInstallHint")}>
            <Switch
              checked={st.prefs.autoInstall}
              disabled={!st.prefs.autoCheck}
              onChange={(_, d) => setPrefs(st.prefs.autoCheck, d.checked)}
              aria-label={t("autoInstall")}
            />
          </Card>
        </>
      )}
      <div className="update-footnote">
        <ShieldCheckmark20Regular />
        <span>
          {t("signed")} {t("dataSafe")}
        </span>
      </div>
    </>
  );
}

/** Minimal Markdown (headings, bullets, bold, code) without HTML injection. */
function ReleaseNotes({ text }: { text: string }) {
  const inline = (s: string, key: number) => {
    const parts = s.split(/(\*\*[^*]+\*\*|`[^`]+`)/g);
    return (
      <span key={key}>
        {parts.map((p, i) =>
          p.startsWith("**") && p.endsWith("**") ? (
            <b key={i}>{p.slice(2, -2)}</b>
          ) : p.startsWith("`") && p.endsWith("`") ? (
            <code key={i} className="mono">
              {p.slice(1, -1)}
            </code>
          ) : (
            p
          ),
        )}
      </span>
    );
  };
  const lines = text.replace(/\r/g, "").split("\n");
  const out: ReactNode[] = [];
  let list: ReactNode[] = [];
  const flush = () => {
    if (list.length) out.push(<ul key={`u${out.length}`}>{list}</ul>);
    list = [];
  };
  lines.forEach((l, i) => {
    const m = l.match(/^\s*[-*]\s+(.*)$/);
    if (m) {
      list.push(<li key={i}>{inline(m[1], i)}</li>);
      return;
    }
    flush();
    const h = l.match(/^#{1,6}\s+(.*)$/);
    if (h) out.push(<div key={i} className="update-notes-h">{inline(h[1], i)}</div>);
    else if (l.trim()) out.push(<p key={i}>{inline(l, i)}</p>);
  });
  flush();
  return <div className="update-notes-body selectable">{out}</div>;
}

/** Shows a toast when the automatic startup check found an update. */
export function useUpdateNotifications() {
  const app = useApp();
  const { lang } = useI18n();
  useEffect(() => {
    const { t } = updateT(lang);
    const un = listen<UpdateStatus>("update-status", (e) => {
      const av = e.payload.available;
      if (av && !e.payload.prefs.autoInstall) app.notify("info", t("toastAvailable", { v: av.version }), t("toastOpen"));
    });
    return () => {
      un.then((f) => f());
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [lang]);
}
