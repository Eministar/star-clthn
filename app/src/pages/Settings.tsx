import { useEffect, useState } from "react";
import { Button, Dropdown, Input, Option, SpinButton, Switch } from "@fluentui/react-components";
import {
  Color24Regular,
  DocumentFolder24Regular,
  Flash24Regular,
  History24Regular,
  Info24Regular,
  LocalLanguage24Regular,
  ShieldError24Regular,
  EyeTracking24Regular,
} from "@fluentui/react-icons";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { api, Settings } from "../api";
import { Key, useI18n } from "../i18n";
import { useApp } from "../state";
import { Card, PageTitle } from "../components/common";
import { UpdatePanel } from "../components/UpdatePanel";

export function SettingsPage() {
  const { t, lang } = useI18n();
  const de = lang === "de";
  const app = useApp();
  const s = app.settings;
  const [index,setIndex]=useState<{available:boolean;count:number|null}>();
  const [indexing,working]=useState(false);
  useEffect(()=>{invoke<{available:boolean;count:number|null}>("legacy_status").then(setIndex).catch(()=>setIndex(undefined))},[s?.gtaDir]);
  const [draftDir, setDraftDir] = useState(s?.projectsDir ?? "");
  useEffect(() => setDraftDir(s?.projectsDir ?? ""), [s?.projectsDir]);
  if (!s) return null;

  const update = (patch: Partial<Settings>) => app.setSettings({ ...s, ...patch });
  const autoWorkers = Math.max(1, Math.min(8, (navigator.hardwareConcurrency || 2) - 1));

  return (
    <div className="page">
      <PageTitle>{t("settings.title")}</PageTitle>

      <UpdatePanel />
      <Card icon={<DocumentFolder24Regular />} title="GTA V · PC Legacy">
        <div className="stack">
          <span>{s.gtaDir || (de ? "Kein Spielordner ausgewählt" : "No game folder selected")}</span>
          {index?.available&&<><div className="muted">{de?"Freemode direkt aus GTA V lesen. Wähle nur eine vertrauenswürdige CodeWalker.Core.dll aus deiner CodeWalker-Installation. Benötigt .NET 8.":"Read Freemode directly from GTA V. Select only a trusted CodeWalker.Core.dll from your CodeWalker installation. Requires .NET 8."}</div>
          <Button disabled={indexing} onClick={async()=>{working(true);try{
            const count=await invoke<number|null>("index_game");
            if(count){setIndex({available:true,count});if(s.freemodeDir)await update({freemodeDir:null});}
          }catch(e){app.notify("error",String((e as Error).message??e))}finally{working(false)}}}>
          {indexing?"…":index.count?"CodeWalker · "+index.count+" · "+(de?"Aktualisieren":"Refresh"):(de?"Mit CodeWalker einlesen":"Index with CodeWalker")}</Button></>}
          <div className="muted">{de?"Optionaler Freemode-Ordner hat Vorrang.":"An optional Freemode folder overrides the game index."}</div>
          <div>
            {[true,false].map(auto=><Button key={String(auto)} onClick={async()=>{
              try {
                const path=auto?null:await open({directory:true});
                if(!auto&&!path)return;
                const gtaDir=await invoke<string|null>("gta_installation",{path});
                if(gtaDir)await update({gtaDir});
                else app.notify("error",de?"Keine passende Installation gefunden":"No matching installation found");
              }catch(e){app.notify("error",String(e))}
            }}>{auto?(de?"Automatisch erkennen":"Detect"):(de?"Auswählen":"Browse")}</Button>)}
            <Button onClick={async()=>{const dir=await open({directory:true});if(dir)await update({freemodeDir:dir})}}>{de?"Freemode-Ordner":"Freemode folder"}</Button>
            {s.freemodeDir&&<Button onClick={()=>update({freemodeDir:null})}>× {s.freemodeDir}</Button>}
            {s.gtaDir&&<Button onClick={()=>update({gtaDir:null})}>{de?"Entfernen":"Clear"}</Button>}
          </div>
        </div>
      </Card>

      <div className="section-title">
        {t("settings.appearance")}
      </div>
      <Card icon={<Color24Regular />} title={t("settings.theme")}>
        <Dropdown
          value={t(`settings.theme.${s.theme}` as Key)}
          selectedOptions={[s.theme]}
          onOptionSelect={(_, d) => update({ theme: d.optionValue as Settings["theme"] })}
          style={{ minWidth: 220 }}
          aria-label={t("settings.theme")}
        >
          <Option value="system">{t("settings.theme.system")}</Option>
          <Option value="light">{t("settings.theme.light")}</Option>
          <Option value="dark">{t("settings.theme.dark")}</Option>
        </Dropdown>
      </Card>
      <Card icon={<LocalLanguage24Regular />} title={t("settings.language")}>
        <Dropdown
          value={s.language === "system" ? t("settings.language.system") : s.language === "de" ? "Deutsch" : "English"}
          selectedOptions={[s.language]}
          onOptionSelect={(_, d) => update({ language: d.optionValue as Settings["language"] })}
          style={{ minWidth: 220 }}
          aria-label={t("settings.language")}
        >
          <Option value="system">{t("settings.language.system")}</Option>
          <Option value="de">Deutsch</Option>
          <Option value="en">English</Option>
        </Dropdown>
      </Card>

      <div className="section-title">{t("settings.performance")}</div>
      <Card icon={<Flash24Regular />} title={t("settings.workers")} description={t("settings.workersHint", { n: autoWorkers })}>
        <SpinButton
          value={s.workerThreads}
          min={0}
          max={64}
          onChange={(_, d) => {
            const v = d.value ?? parseInt(d.displayValue ?? "", 10);
            if (Number.isFinite(v)) update({ workerThreads: Math.max(0, Math.min(64, v as number)) });
          }}
          style={{ width: 100 }}
          aria-label={t("settings.workers")}
        />
      </Card>

      <div className="section-title">{t("settings.analysis")}</div>
      <Card icon={<ShieldError24Regular />} title={t("settings.maxTexture")} description={t("settings.maxTextureHint")}>
        <Dropdown
          value={`${s.maxTextureSize} px`}
          selectedOptions={[String(s.maxTextureSize)]}
          onOptionSelect={(_, d) => update({ maxTextureSize: Number(d.optionValue) })}
          style={{ minWidth: 120 }}
          aria-label={t("settings.maxTexture")}
        >
          {[512, 1024, 2048, 4096].map((v) => (
            <Option key={v} value={String(v)}>{`${v} px`}</Option>
          ))}
        </Dropdown>
      </Card>

      <Card icon={<EyeTracking24Regular />} title={t("settings.watch")} description={t("settings.watchHint")}>
        <Switch
          checked={s.watchSources}
          onChange={(_, d) => update({ watchSources: d.checked })}
          aria-label={t("settings.watch")}
        />
      </Card>

      <div className="section-title">{t("settings.backups")}</div>
      <Card icon={<History24Regular />} title={t("settings.autoBackup")} description={t("settings.autoBackupHint")}>
        <SpinButton
          value={s.autoBackupHours}
          min={0}
          max={720}
          onChange={(_, d) => {
            const v = d.value ?? parseInt(d.displayValue ?? "", 10);
            if (Number.isFinite(v)) update({ autoBackupHours: Math.max(0, v as number) });
          }}
          style={{ width: 100 }}
          aria-label={t("settings.autoBackup")}
        />
      </Card>
      <Card icon={<History24Regular />} title={t("settings.keep")}>
        <SpinButton
          value={s.backupsToKeep}
          min={1}
          max={500}
          onChange={(_, d) => {
            const v = d.value ?? parseInt(d.displayValue ?? "", 10);
            if (Number.isFinite(v)) update({ backupsToKeep: Math.max(1, v as number) });
          }}
          style={{ width: 100 }}
          aria-label={t("settings.keep")}
        />
      </Card>
      <Card icon={<DocumentFolder24Regular />} title={t("settings.projectsDir")}>
        <Input
          value={draftDir}
          placeholder={app.appInfo?.defaultProjectsDir}
          onChange={(_, d) => setDraftDir(d.value)}
          onBlur={() => update({ projectsDir: draftDir.trim() || null })}
          style={{ width: 320 }}
          aria-label={t("settings.projectsDir")}
        />
        <Button
          onClick={async () => {
            const sel = await open({ directory: true });
            if (typeof sel === "string") update({ projectsDir: sel });
          }}
        >
          {t("projects.choose")}
        </Button>
      </Card>

      <div className="section-title">{t("settings.about")}</div>
      <div className="card stack">
        <div style={{ display: "flex", gap: 16, alignItems: "center" }}>
          <Info24Regular />
          <div className="card-text">
            <span>
              {t("app.title")} · {t("settings.version")} {app.appInfo?.version}
            </span>
            <span className="card-desc">{t("settings.privacy")}</span>
            <span className="card-desc selectable">
              {t("settings.dataDir")}: {app.appInfo?.dataDir}
            </span>
          </div>
          {app.appInfo && <Button onClick={() => api.openFolder(app.appInfo!.logsDir)}>{t("settings.logs")}</Button>}
        </div>
      </div>
    </div>
  );
}
