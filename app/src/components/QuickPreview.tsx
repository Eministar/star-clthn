import { useEffect, useState } from "react";
import { Button, SearchBox, Spinner } from "@fluentui/react-components";
import { FolderOpen20Regular, DocumentSearch20Regular } from "@fluentui/react-icons";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { api, errorMessage, ItemRow, ProjectInfo, itemName } from "../api";
import { useI18n } from "../i18n";
import { useApp } from "../state";
import { ClothingGallery } from "./ClothingGallery";
import { ClothingPreview } from "./ClothingPreview";
import { usePreviewRequest } from "./previewRequests";
import { usePagedRows } from "./VirtualList";

export const launchPreview = (path:string) => invoke("quick_launch",{path});
export function QuickButtons() {
  const de=useI18n().lang==="de";
  const app=useApp();
  async function pick(directory:boolean) {
    try {
      const file=await open({directory,filters:directory?undefined:[{name:"Clothing",extensions:["zip","ytd","ydd","yld"]}]});
      if(file) await launchPreview(file);
    } catch(e) {app.notify("error",errorMessage(e));}
  }
  return <div className="toolbar" style={{flexWrap:"wrap"}}>
    <Button icon={<DocumentSearch20Regular/>} onClick={()=>pick(false)}>{de?"ZIP oder Datei ansehen":"Preview ZIP or file"}</Button>
    <Button icon={<FolderOpen20Regular/>} onClick={()=>pick(true)}>{de?"Pack-Ordner ansehen":"Preview pack folder"}</Button>
    <span className="muted">{de?"Ohne Projekt oder Merge":"No project or merge needed"}</span>
  </div>;
}
type Index = { project:ProjectInfo; variant:number|null; selected:number|null; files:number; unknown:number; copies:number };
let pending: Promise<Index> | undefined;
export function QuickPreview({path}:{path:string}) {
  const app=useApp(), de=useI18n().lang==="de";
  const [index,set]=useState<Index>();
  const [error,fail]=useState("");
  useEffect(()=>{
    let live=true;
    pending ??= invoke<Index>("quick_index");
    pending.then(index=>{if(live){app.setProject(index.project);set(index)}}).catch(e=>{if(live)fail(errorMessage(e))});
    return ()=>{live=false};
  },[]);
  return <main className="detached-preview" style={{display:"flex",flexDirection:"column",gap:10}}>
    <h1 className="truncate" title={path}>{path.split(/[\\/]/).pop()} · {de?"Schnellvorschau":"Quick preview"}</h1>
    <QuickButtons/>
    {error ? <div role="alert">{error}</div> : index ? <Browser index={index}/> :
      <Spinner label={de?"Kleidung und Varianten werden erkannt…":"Detecting clothing and variants…"}/>}
  </main>;
}
function Browser({index}:{index:Index}) {
  const de=useI18n().lang==="de";
  const [query,search]=useState("");
  const [id,select]=useState<number|null>(index.selected);
  const rows=usePagedRows<ItemRow>((offset,limit)=>api.listItems({search:query},offset,limit),[query]);
  const detail=usePreviewRequest(id==null?null:String(id),()=>api.getItem(id!));
  const first=rows.total?rows.get(0):undefined;
  useEffect(()=>{if(rows.total===1 && first && id===null) select(first.id)},[rows.total,first,id]);
  return <>
    <div className="toolbar">
      <SearchBox placeholder={de?"Kleidung suchen":"Search clothing"} value={query} onChange={(_,d)=>{search(d.value);select(null)}}/>
      <span data-testid="pack-summary">{rows.total??"…"} {de?"Teile":"items"} · {index.files} {de?"Dateien":"files"} · {index.copies} {de?"identische Einträge ausgeblendet":"identical entries hidden"}</span>
      {index.unknown>0 && <span>{index.unknown} {de?"ohne Slot":"without slot"}</span>}
    </div>
    <div style={{display:"flex",flex:1,minHeight:0,gap:16}}>
      {rows.error ? <div role="alert">{errorMessage(rows.error)}</div> : !rows.total ?
        <div>{de?"Keine Treffer":"No results"}</div> :
        <div style={{display:"flex",minWidth:205,flex:id===null?1:"0 1 32%"}}>
          <ClothingGallery total={rows.total} get={rows.get} selected={id} batch={[]} toggle={select} select={select} open={select}
            contextMenu={(e,id)=>{e.preventDefault();select(id)}} mode="auto" size={182}/>
        </div>}
      {id!==null && <section style={{flex:1,minWidth:0,overflow:"auto"}}>
        {detail?.error ? <div role="alert">{detail.error}</div> : detail?.value ?
          <><div className="toolbar">
            <strong>{detail.value.item.label || itemName(detail.value.item)}</strong>
            <span className="muted">{detail.value.item.sourceName}</span>
            {(rows.total??0)>1 && <Button onClick={()=>select(null)}>{de?"Alle Teile":"All items"}</Button>}
          </div>
          <ClothingPreview key={id} detail={detail.value} detached initialVariant={index.selected===id ? index.variant??undefined : undefined}/></> : <Spinner/>}
      </section>}
    </div>
  </>;
}
