import { Button, Checkbox, Field, Select } from "@fluentui/react-components";
import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import { api, errorMessage, ItemDetail, itemName } from "../api";
import { useI18n } from "../i18n";
import { useApp } from "../state";

type Pick = { itemId: number; variantId?: number };
type Saved = { id: string; document: { name: string }; picks: (Pick | null)[] };
type Row = { prop:boolean; slot:number; collection:string; drawable:number; global:number; texture:number; count:number; textures:number };
type Job = { id:string; action:string; photo:boolean };
type Status = { running:boolean; sent?:boolean; pending?:Job; hasImage?:boolean;
  report?: { id:string; gender:string; status:string; failedPart?:number; rows?:Row[]; requested?:Job } };
const call = <T,>(action:string,input?:unknown) => invoke<T>("inspector_control",{action,input});

export function Inspector() {
  const app = useApp();
  const de = useI18n().lang === "de";
  const [status,setStatus] = useState<Status>();
  const [token,setToken] = useState("");
  const [photo,setPhoto] = useState(false);
  const [outfits,setOutfits] = useState<Saved[]>([]);
  const [selected,select] = useState("");
  const [parts,setParts] = useState<{ detail:ItemDetail; pick:Pick }[]>([]);
  const [image,setImage] = useState("");
  const [busy,setBusy] = useState(false);
  const fail = (e:unknown) => app.notify("error",errorMessage(e));
  const task = async (fn:()=>Promise<void>) => {
    setBusy(true);
    try { await fn(); setStatus(await call<Status>("status")); } catch(e){ fail(e); }
    finally { setBusy(false); }
  };
  useEffect(()=>{
    let live=true;
    const poll=()=>call<Status>("status").then(s=>{if(live)setStatus(s)}).catch(()=>{});
    void poll();
    const timer=setInterval(poll,1500);
    return ()=>{live=false;clearInterval(timer)};
  },[]);
  useEffect(()=>{
    let live=true;
    setParts([]); select(""); setOutfits([]);
    if(app.project)invoke<Saved[]>("list_outfits").then(v=>{if(live)setOutfits(v)}).catch(fail);
    return ()=>{ live=false };
  },[app.project?.id,app.dataVersion]);
  const saved=outfits.find(x=>x.id===selected);
  useEffect(()=>{
    let live=true;
    setParts([]);
    if(saved)Promise.all(saved.picks.map(async pick=>{
      if(!pick)throw Error(de?"Zuordnung fehlt":"Missing assignment");
      return {detail:await api.getItem(pick.itemId),pick};
    })).then(v=>{if(live)setParts(v)}).catch(fail);
    return ()=>{live=false};
  },[saved]);
  const result=status?.report;
  useEffect(()=>{
    let live=true;
    setImage("");
    if(status?.hasImage && result)call<string>("image",result.id).then(img=>{if(live)setImage(img)}).catch(fail);
    return ()=>{live=false};
  },[result?.id,status?.hasImage]);
  const queue=(action:string)=>task(async()=>{
    await call("queue",{action,photo,projectId:app.project?.id,picks:parts.map(p=>p.pick)});
  });
  const pending=status?.pending;
  const disabled=busy||!!pending;
  return <section className="stack" style={{ maxWidth:950 }}>
    <h2>FiveM Inspector · 127.0.0.1:47946</h2>
    <div>{de?"star_inspector auf dem lokalen Testserver starten und command.starinspect nur dem Tester erlauben. Die Sitzung endet mit STAR.":"Start star_inspector on the local test server and grant command.starinspect only to the tester. The session ends when STAR closes."}</div>
    <div className="toolbar">
      {status?.running
        ? <Button disabled={busy} onClick={()=>task(async()=>{ await call("stop");setToken(""); })}>{de?"Sitzung beenden":"End session"}</Button>
        : <Button appearance="primary" disabled={!status||busy} onClick={()=>task(async()=>setToken((await call<{token:string}>("start")).token))}>{de?"Lokale Sitzung starten":"Start local session"}</Button>}
      {token && <Button onClick={()=>task(async()=>{
        await navigator.clipboard.writeText("set star_inspector_token "+token);
        app.notify("success",de?"Nur in die FXServer-Konsole einfügen.":"Paste only in the FXServer console.");
      })}>{de?"Serverbefehl mit Sitzungsschlüssel kopieren":"Copy server command with session key"}</Button>}
    </div>
    {status?.running && <>
      <div className="muted">{de?"Den kopierten Befehl ausschließlich in der lokalen FXServer-Konsole ausführen. Nach einem Tabwechsel ggf. eine neue Sitzung starten.":"Run the copied command only in the local FXServer console. Restart the session if the key is lost."}</div>
      <Field label={de?"Gespeichertes Outfit":"Saved outfit"}>
        <Select disabled={disabled} value={selected} onChange={e=>select(e.target.value)}>
          <option value="">{de?"Für den aktuellen Charakter leer lassen":"Leave empty for current character"}</option>
          {outfits.map(o=><option key={o.id} value={o.id} disabled={o.picks.some(p=>!p)}>{o.document.name}{o.picks.some(p=>!p)?" ⚠":""}</option>)}
        </Select>
      </Field>
      {parts.map(({detail,pick},i)=><Field key={pick.itemId} label={itemName(detail.item)+" · "+detail.item.collection}>
        <Select disabled={disabled||!detail.variations.length} value={pick.variantId??""} onChange={e=>{
          const variantId=Number(e.target.value);
          setParts(prev=>prev.map((p,n)=>n===i?{...p,pick:{...p.pick,variantId}}:p));
        }}>
          {!detail.variations.length&&<option value="">0</option>}
          {detail.variations.map(v=><option key={v.file.id} value={v.file.id}>{v.file.fileName}</option>)}
        </Select>
      </Field>)}
      <Checkbox checked={photo} disabled={disabled} label={de?"Spielbild anfordern (screenshot-basic, inklusive HUD)":"Request screenshot (screenshot-basic, including HUD)"} onChange={(_,d)=>setPhoto(d.checked===true)}/>
      <div className="toolbar">
        <Button disabled={disabled} onClick={()=>queue("inspect")}>{de?"Aktuelle Slots abfragen":"Read current slots"}</Button>
        <Button disabled={disabled||!parts.length} onClick={()=>queue("check")}>{de?"IDs prüfen":"Check IDs"}</Button>
        <Button disabled={disabled||!parts.length} onClick={()=>queue("apply")}>{de?"Anprobe anfordern":"Request try-on"}</Button>
      </div>
      {pending&&<div role="status">{status.sent?(de?"Warte auf Testbericht…":"Waiting for report…"):<>
        {de?"Im Spiel innerhalb von 90 Sekunden bestätigen":"Confirm in game within 90 seconds"} <code>/starinspect {pending.action}{pending.photo?" photo":""}</code>
      </>}</div>}
      {result&&<>
        <div role="status">{result.requested?.action} · {result.gender} · {result.status} {result.failedPart?"#"+result.failedPart:""}</div>
        {!!result.rows?.length&&<table style={{textAlign:"left"}}><thead><tr>
          <th>Slot</th><th>Collection</th><th>{de?"Lokal":"Local"}</th><th>Global</th><th>{de?"Textur":"Texture"}</th><th>{de?"Anzahl":"Count"} ({result.requested?.action==="inspect"?"global":"collection"})</th>
        </tr></thead><tbody>{result.rows.map(row=><tr key={String(row.prop)+row.slot}><td>{row.prop?"Prop":"Component"} {row.slot}</td><td>{row.collection||"—"}</td><td>{row.drawable}</td><td>{row.global}</td><td>{row.texture} / {row.textures}</td><td>{row.count}</td></tr>)}</tbody></table>}
        {result.requested?.photo&&!status.hasImage&&<div>{de?"Kein Screenshot empfangen.":"No screenshot received."}</div>}
        {image&&<img alt="FiveM" src={"data:image/png;base64,"+image} style={{width:"100%"}}/>}
      </>}
    </>}
  </section>;
}

