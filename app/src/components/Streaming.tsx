import { Button } from "@fluentui/react-components";
import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { save } from "@tauri-apps/plugin-dialog";
import { SourceRow, errorMessage, formatBytes } from "../api";
import { useApp } from "../state";
import { useI18n } from "../i18n";

type Lod = { vertices:number; triangles:number; geometryBytes:number };
type Item = {
  id:number; label:string; textureBytes:number; geometryBytes:number;
  models:[string, {lods: Record<string,Lod>}][]; tips:string[]; warnings:string[];
};
type Report = {
  diskBytes:number; estimatedTextureBytes:number; estimatedGeometryBytes:number;
  items:number; top:Item[]; duplicateGroups:number; incomplete:number; files:number; analyzedFiles:number;
};

export function Streaming({source}: {source:SourceRow}) {
  const app = useApp();
  const de = useI18n().lang === "de";
  const [id, select] = useState<number>();
  const job = app.jobs.find(j => j.id === id);
  const busy = job?.status === "running";
  const report:Report | undefined = job?.result;
  const tips: Record<string, string> = {
    denseMesh: de ? "LOD über 30.000 Dreiecke prüfen" : "Check LOD over 30k triangles",
    singleLod: de ? "Weitere LODs prüfen" : "Consider lower LODs",
    textureBudget: de ? "Texturen ab 32 MiB prüfen" : "Review textures from 32 MiB",
    largeTexture: de ? "Auflösung über 2K prüfen" : "Check resolution above 2K",
    duplicates: de ? "Identische Dateien vergleichen" : "Compare identical files",
    mipmaps: de ? "Mipmaps prüfen" : "Review mipmaps",
    incomplete: de ? "Unvollständige Daten" : "Incomplete data",
  };
  async function run(exportJson:boolean) {
    try {
      const path = exportJson ? await save({defaultPath:"streaming.json",filters:[{name:"JSON",extensions:["json"]}]}) : null;
      if (exportJson && !path) return;
      select(await invoke<number>("streaming_report", {project:app.project?.id, source:source.id, path}));
    } catch(e) { app.notify("error",errorMessage(e)); }
  }
  return <div style={{marginBlock:8}}>
    <Button size="small" disabled={busy} onClick={() => run(false)}>Streaming</Button>{" "}
    <Button size="small" disabled={busy} onClick={() => run(true)}>{de?"Bericht als JSON…":"JSON report…"}</Button>
    {report && <div data-testid="streaming-results" style={{marginBlock:8,overflowWrap:"anywhere"}}>
      <strong>{de?"Schätzung aus dem Index · keine Spielmessung":"Index estimate · no runtime measurements"}</strong>
      <div>{de?"Gesamtgröße":"Disk size"} {formatBytes(report.diskBytes)} · {report.analyzedFiles}/{report.files} {de?"Dateien zugeordnet":"files mapped"}</div>
      <div>{de?"Texturen":"Textures"} {formatBytes(report.estimatedTextureBytes)} · {de?"Geometrie":"Geometry"} {formatBytes(report.estimatedGeometryBytes)}</div>
      <div>{report.duplicateGroups} {de?"Duplikatgruppen":"duplicate groups"} · {report.incomplete} {de?"unvollständig":"incomplete"}</div>
      <div className="muted">{de?"Nach Speicherbedarf aller Varianten und LODs":"Ranked by all variants and LODs"} ({report.top.length}/{report.items})</div>
      {report.top.map(i=><details key={i.id}>
        <summary style={{cursor:"pointer"}}>{formatBytes(i.textureBytes+i.geometryBytes)} · {i.label}</summary>
        <div>{i.tips.map(t=>tips[t]).join(" · ")}</div>
        {i.warnings.map((w,n)=><div key={n}>{w}</div>)}
        {i.models.map(([file,m])=><div key={file}><strong>{file}</strong>
          {Object.entries(m.lods).map(([name,l])=><div key={name}>{name} · {l.vertices} V · {l.triangles} △ · {formatBytes(l.geometryBytes)}</div>)}
        </div>)}
      </details>)}
    </div>}
  </div>;
}
