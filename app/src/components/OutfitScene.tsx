import * as THREE from "three";
import { invoke } from "@tauri-apps/api/core";
import { Button, Checkbox, Slider } from "@fluentui/react-components";
import { save } from "@tauri-apps/plugin-dialog";
import { useEffect, useRef, useState } from "react";
import { createViewer, applyMaterials } from "./ModelViewer";
import { api, errorMessage, PreviewGeometry, PreviewMaterials } from "../api";
import type { Part } from "../pages/Outfits";
import { useI18n } from "../i18n";

import { makeRig, type Joint, type Pose } from "./FreemodeRig";

type Crossings = {
  models: string[];
  triangles: number;
  hits: { parts: [number, number]; segment: [number[], number[]] }[];
  truncated: boolean;
};
export default function OutfitScene({ parts }: { parts: Part[] }) {
  const host = useRef<HTMLDivElement>(null);
  const viewer = useRef<ReturnType<typeof createViewer> | null>(null);
  const [error, setError] = useState("");
  const [ready, setReady] = useState(false);
  const [light, setLight] = useState(100);
  const [bg, setBg] = useState("#242932");
  const [ortho, setOrtho] = useState(false);
  const [analysis, show] = useState<Crossings>();
  const [checking, check] = useState(false);
  const request = useRef(0);
  const visible = parts.filter((p) => !p.hidden);
  const [useBody, toggleBody] = useState(false);
  const [torso, chooseTorso] = useState(0),
    [head, chooseHead] = useState(0),
    [hair, chooseHair] = useState(1),
    [skin, chooseSkin] = useState(0);
  const [hit, selectHit] = useState(0);
  const body =
    useBody && parts.length
      ? {
          gender: parts[0].detail.item.gender,
          head, hair, torso,
          skin,
          exclude: visible.map((p) => p.detail.item.slotCode),
        }
      : null;
  async function analyze(exportFile = false) {
    const ticket = ++request.current;
    check(true);
    try {
      const path = exportFile
        ? await save({ defaultPath: "clipping.json", filters: [{ name: "JSON", extensions: ["json"] }] })
        : null;
      if ((exportFile && !path) || request.current !== ticket) return;
      const r = await invoke<Crossings>("static_crossings", {
        ids: visible.map((p) => p.detail.drawables[0].id),
        path,
        body,
      });
      if (request.current === ticket) {
        selectHit(0);
        show(r);
      }
    } catch (e) {
      if (request.current === ticket) setError(errorMessage(e));
    } finally {
      if (request.current === ticket) check(false);
    }
  }
  useEffect(() => {
    const v = viewer.current;
    if (!v || !analysis?.hits.length) return;
    const geometry = new THREE.BufferGeometry();
    geometry.setAttribute(
      "position",
      new THREE.Float32BufferAttribute(
        analysis.hits.flatMap((hit) => hit.segment.flat()),
        3,
      ),
    );
    const lines = new THREE.LineSegments(
      geometry,
      new THREE.LineBasicMaterial({
        color: 0xff3344,
        depthTest: false,
        depthWrite: false,
        transparent: true,
      }),
    );
    lines.rotation.x = -Math.PI / 2;
    lines.renderOrder = 10000;
    v.group.add(lines);
    v.refresh();
    return () => {
      v.group.remove(lines);
      lines.geometry.dispose();
      lines.material.dispose();
      v.refresh();
    };
  }, [analysis]);
  const [bones, setBones] = useState(false);
  const [rig, setRig] = useState<ReturnType<typeof makeRig>>();
  const [pose, setPose] = useState<Pose>("bind");
  const [playing, play] = useState(false);
  const [rate, setRate] = useState(1);
  const [loop, setLoop] = useState(true);
  const [frame, seek] = useState(0);
  const moving = pose==="walk" || pose==="sprint";
  const currentFrame = useRef(frame);
  currentFrame.current = frame;
  useEffect(() => {
    if (!playing || !rig || !ready || !moving) return;
    let id=0;
    const start=performance.now(), initial=currentFrame.current;
    const tick=(now:number)=>{
      const next = initial + Math.floor(Math.max(0,now-start)*rate*(pose==="walk"?60:90)/1000);
      if (!loop && next>=60) { seek(60); play(false); return; }
      seek(next%60);
      id=requestAnimationFrame(tick);
    };
    id=requestAnimationFrame(tick);
    return ()=>cancelAnimationFrame(id);
  },[playing,rig,ready,moving,rate,loop,pose]);
  useEffect(()=>{
    if(!rig || !ready) return;
    rig.lines.visible=bones;
    rig.pose(pose,frame);
    viewer.current?.refresh();
  },[rig,ready,bones,pose,frame]);
  const [wire, setWire] = useState(false);
  const { lang } = useI18n();
  const de = lang === "de";
  useEffect(() => {
    try {
      viewer.current = createViewer(host.current!, () => setError("WebGL"));
      Object.assign(viewer.current.canvas.style, { width: "100%", height: "100%", display: "block" });
    } catch (e) {
      setError(errorMessage(e));
    }
    return () => {
      request.current++;
      viewer.current?.dispose();
      viewer.current = null;
    };
  }, []);
  useEffect(() => {
    viewer.current?.configure(ortho, light, bg);
  }, [ortho, light, bg]);
  useEffect(() => {
    const v = viewer.current;
    if (!v) return;
    let live = true;
    const clean: (() => void)[] = [];
    request.current++;
    show(undefined);
    check(false);
    setRig(undefined);
    setReady(false);
    setError("");
    v.clear();
    async function load() {
      const meshes: PreviewGeometry["meshes"] = [];
      const groups = [];
      let bytes = 0;
      if (body) {
        const base = await invoke<{ geometry: PreviewGeometry; maps: PreviewMaterials }[]>("freemode", {
          body,
        });
        if (!live) return;
        for (const { geometry: geo, maps } of base) {
          bytes +=
            geo.meshes.reduce((n, m) => n + m.vertices.length + m.indices.length, 0) +
            Object.values(maps.images).reduce((n, s) => n + s.length, 0);
          groups.push({ start: meshes.length, count: geo.meshes.length, maps });
          meshes.push(...geo.meshes);
        }
      }
      for (const part of parts) {
        if (!live || part.hidden) continue;
        const id = part.detail.drawables[0].id;
        const info = await api.clothingModelInfo(id);
        if (!live) return;
        if (info.length !== 1 || !info[0].lods.length)
          throw Error(de ? "Modell nicht eindeutig" : "Ambiguous model");
        const geo = await api.clothingModelGeometry(id, 0, info[0].lods[0]);
        if (!live) return;
        const maps = await api.clothingModelTextures(id, 0, part.variantId);
        if (!live) return;
        bytes +=
          geo.meshes.reduce((n, m) => n + m.vertices.length + m.indices.length, 0) +
          Object.values(maps.images).reduce((n, s) => n + s.length, 0);
        if (bytes > 128 * 1024 * 1024)
          throw Error(de ? "Outfit zu groß für die Vorschau" : "Outfit exceeds preview budget");
        groups.push({ start: meshes.length, count: geo.meshes.length, maps });
        meshes.push(...geo.meshes);
      }
      if (!live || !meshes.length) return;
      const notes = groups.flatMap((g) => g.maps.warnings);
      let current: ReturnType<typeof makeRig> | undefined;
      if (body && meshes.every(m => "skin" in m && m.skin)) {
        try {
          const joints = await invoke<Joint[]>("freemode_skeleton", {gender:body.gender});
          if(!live) return;
          if(joints.length!==128) throw Error("Expected 128 Freemode bones");
          current = makeRig(joints);
          clean.push(current.dispose);
        } catch (e) { if(!live) return; notes.push(errorMessage(e)); }
      } else if (body) notes.push(de?"Grundpose: Fehlende oder inkompatible Gewichte":"Bind pose: missing or incompatible weights");
      v!.setGeometry({ meshes, lod: "", warnings: [] },current?.skeleton);
      if (current) {
        current.lines.visible=false;
        v!.group.add(current.lines);
        setRig(current);
      }
      for (const { start, count, maps } of groups)
        clean.push(
          applyMaterials(
            v!,
            maps,
            true,
            true,
            true,
            () => setError("Texture"),
            v!.group.children.slice(start, start + count),
          ),
        );
      setError(notes.join(" · "));
      setReady(true);
    }
    void load().catch((e) => {
      if (live) setError(errorMessage(e));
    });
    return () => {
      live = false;
      clean.forEach((f) => f());
      v.clear();
    };
  }, [parts, de, useBody, torso, skin, head, hair]);
  useEffect(() => {
    const v = viewer.current;
    if (v) {
      for (const m of v.group.children)
        if ("material" in m) (m.material as { wireframe: boolean }).wireframe = wire;
      v.refresh();
    }
  }, [wire, ready]);
  const screenshot = async () => {
    try {
      const img = await viewer.current?.screenshot();
      if (!img) return;
      const path = await save({ defaultPath: "outfit.png", filters: [{ name: "PNG", extensions: ["png"] }] });
      if (path) await api.savePreviewPng(path, Array.from(new Uint8Array(await img.arrayBuffer())));
    } catch (e) {
      setError(errorMessage(e));
    }
  };
  return (
    <div className="stack outfit-stage">
      <div className="outfit-viewport">
      {!visible.length && <div className="outfit-empty">{parts.length ? (de ? "Alle Teile ausgeblendet" : "All items hidden") : (de ? "Vorschau" : "Preview")}</div>}
      <div
        className="outfit-host" aria-busy={!ready&&!!visible.length&&!error}
        ref={host}
        style={{
          position: "relative",
          flex: 1,
          minHeight: 0,
          overflow: "hidden",
          background: bg,
          borderRadius: 6,
        }}
      />
      </div>
      {!ready&&!!visible.length&&!error&&<div role="status">{de?"Modelle werden geladen…":"Loading models…"}</div>}
      {analysis && (
        <div role="status" data-testid="crossings">
          {analysis.truncated ? (de ? "Teilergebnis · " : "Partial · ") : ""}
          {analysis.hits.length} {de ? "Schnittlinien" : "crossings"} · {analysis.triangles}{" "}
          {de ? "Dreiecke" : "triangles"}
          {!!analysis.hits.length && (
            <div>
              <Button
                size="small"
                onClick={() => {
                  const v = viewer.current;
                  v?.setView("front");
                  v?.focusSegment(analysis.hits[hit].segment);
                  v?.zoomBy(4);
                  selectHit((hit + 1) % analysis.hits.length);
                }}
              >
                ⌖ {hit + 1} · {analysis.hits[hit].parts.map((i) => analysis.models[i].split("^").pop()).join(" / ")}
              </Button>
            </div>
          )}
          <div className="muted">
            {de
              ? "Statische Geometrie. Sichtbare Fehler im Spiel separat prüfen."
              : "Static geometry. Verify visual defects in game."}
          </div>
          <Button size="small" disabled={checking} onClick={() => analyze(true)}>
            JSON
          </Button>
          <Button size="small" disabled={checking} onClick={() => show(undefined)}>
            ×
          </Button>
        </div>
      )}
      {error && (
        <details open={!ready}><summary>{de?"Modellhinweise":"Model notes"}</summary><div role="alert">{error}</div></details>
      )}
      <div className="outfit-tools outfit-camera">
        {(["front", "back", "left", "right", "reset"] as const).map((view, i) => (
          <Button size="small" key={view} onClick={() => viewer.current?.setView(view)}>
            {de ? ["Vorne", "Hinten", "Links", "Rechts", "Zurücksetzen"][i] : view}
          </Button>
        ))}
        <Button size="small" disabled={!ready} onClick={screenshot}>
          PNG
        </Button>
      </div>
      <div className="outfit-tools">
        <Button
          size="small"
          disabled={checking || !ready || (!!rig && pose!=="bind") || visible.length < (body ? 1 : 2) || visible.length > 16}
          onClick={() => analyze()}
        >
          {checking ? "…" : "Clipping"}
        </Button>
        <Checkbox
          label="Freemode"
          disabled={!parts.length && !useBody}
          checked={useBody}
          onChange={() => toggleBody(!useBody)}
        />
        {useBody && (
          <>
            {rig && <>
            <Checkbox label={de ? "Skelett" : "Skeleton"} checked={bones} onChange={() => setBones(!bones)} />
            {bones && <span data-testid="joint-count">{rig.skeleton.bones.length}</span>}
            <select data-testid="pose" aria-label="Pose" value={pose} disabled={checking} onChange={e=>{
              setPose(e.target.value as Pose); play(false); seek(0); show(undefined);
            }}>
              <option value="bind">{de?"Grundpose":"Bind pose"}</option>
              <option value="t">T-Pose</option>
              <option value="stand">{de?"Stehen":"Standing"}</option>
              <option value="sit">{de?"Sitzen":"Sitting"}</option>
              <option value="walk">{de?"Gehen":"Walk"}</option>
              <option value="sprint">Sprint</option>
            </select>
            {moving && <>
              <Button size="small" onClick={()=>{ if(!playing&&frame===60) seek(0);play(!playing); }}>{playing?"Pause":"Play"}</Button>
              <input aria-label="Frame" type="range" min={0} max={60} value={frame} onChange={e=>{play(false);seek(+e.target.value)}}/>
              <output data-testid="frame">{frame}/60</output>
              <select aria-label={de?"Tempo":"Speed"} value={rate} onChange={e=>setRate(+e.target.value)}>
                {[.25,.5,1,1.5,2].map(n=><option key={n} value={n}>{n}×</option>)}
              </select>
              <Checkbox label="Loop" checked={loop} onChange={()=>setLoop(!loop)}/>
            </>}
            </>}
            {([
              ["head", de ? "Kopf" : "Head", head, chooseHead, 46],
              ["hair", de ? "Haare" : "Hair", hair, chooseHair, 16],
              ["uppr", "Torso", torso, chooseTorso, 16],
            ] as const).map(([slot, label, value, change, count]) => (
              <label key={slot}>{label}{" "}
                <select value={value} disabled={body?.exclude.includes(slot)} onChange={e => change(Number(e.target.value))}>
                  {Array.from({ length: count }, (_, i) => <option key={i} value={i}>{i}</option>)}
                </select>
              </label>
            ))}
            <label>
              {de ? "Hose/Schuhe" : "Pants/shoes"}{" "}
              <select value={skin} onChange={(e) => chooseSkin(+e.target.value)}>
                {Array.from("abcdefghijklmnop").map((l, i) => (
                  <option value={i} key={l}>
                    {l}
                  </option>
                ))}
              </select>
            </label>
          </>
        )}
        <details className="outfit-display">
          <summary>{de ? "Darstellung" : "Display"}</summary>
          <div className="outfit-tools">
        <Checkbox label="Ortho" checked={ortho} onChange={() => setOrtho(!ortho)} />
        <Checkbox label="Wireframe" checked={wire} onChange={() => setWire(!wire)} />
        <Slider
          min={10}
          max={200}
          value={light}
          onChange={(_, d) => setLight(d.value)}
          aria-label={de ? "Licht" : "Light"}
        />
        <input type="color" aria-label={de ? "Hintergrund" : "Background"} value={bg} onChange={(e) => setBg(e.target.value)} />
          </div>
        </details>
      </div>
    </div>
  );
}
