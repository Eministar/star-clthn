import { Button, Checkbox, Field, Select, Slider, Spinner } from "@fluentui/react-components";
import { ArrowReset20Regular, Camera20Regular } from "@fluentui/react-icons";
import { save } from "@tauri-apps/plugin-dialog";
import { ReactNode, useEffect, useRef, useState } from "react";
import * as THREE from "three";
import { OrbitControls } from "three/addons/controls/OrbitControls.js";
import { api, errorMessage, FileRow, PreviewGeometry, PreviewMaterials } from "../api";
import { useI18n } from "../i18n";
import { useApp } from "../state";
import { usePreviewRequest } from "./previewRequests";

const VIEWS = {
  front: [0, 0, 1],
  back: [0, 0, -1],
  left: [-1, 0, 0],
  right: [1, 0, 0],
  reset: [0.45, 0.18, 1],
} as const;
type View = keyof typeof VIEWS;

function decode(base64: string) {
  return Uint8Array.from(atob(base64), (c) => c.charCodeAt(0)).buffer;
}

function createMesh(source: PreviewGeometry["meshes"][number]) {
  const geo = new THREE.BufferGeometry();
  const data = new THREE.InterleavedBuffer(new Float32Array(decode(source.vertices)), 12);
  for (const [name, size, offset] of [["position", 3, 0], ["normal", 3, 3], ["uv", 2, 6], ["tangent", 4, 8]] as const) {
    if (name === "tangent") continue; // Three derives the tangent basis from the UV gradients.
    geo.setAttribute(name, new THREE.InterleavedBufferAttribute(data, size, offset));
  }
  // Missing normals are represented by zero vectors.
  if (data.array[3] === 0 && data.array[4] === 0 && data.array[5] === 0) geo.deleteAttribute("normal");
  geo.setIndex(new THREE.BufferAttribute(new Uint32Array(decode(source.indices)), 1));
  if (!geo.hasAttribute("normal")) geo.computeVertexNormals();
  const material = new THREE.MeshPhongMaterial({ side: THREE.DoubleSide, color: 0xbbbec4, shininess: 12, specular: 0x151515 });
  const mesh = new THREE.Mesh(geo, material);
  mesh.userData = { shader: source.shader, hasUv: source.hasUv };
  return mesh;
}

function createViewer(host: HTMLDivElement, lost: () => void) {
  const renderer = new THREE.WebGLRenderer({ antialias: true, powerPreference: "high-performance" });
  renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 1.5));
  renderer.domElement.tabIndex = 0;
  renderer.domElement.setAttribute("role", "img");
  host.append(renderer.domElement);
  const scene = new THREE.Scene();
  scene.background = new THREE.Color("#242932");
  const perspective = new THREE.PerspectiveCamera(42, 1, .01, 100);
  const orthographic = new THREE.OrthographicCamera(-1, 1, 1, -1, .01, 100);
  const controls = new OrbitControls<THREE.PerspectiveCamera | THREE.OrthographicCamera>(perspective, renderer.domElement);
  controls.listenToKeyEvents(renderer.domElement);
  controls.zoomToCursor = true;
  controls.minDistance = .12;
  controls.maxDistance = 25;
  controls.minZoom = .12;
  controls.maxZoom = 12;
  const group = new THREE.Group();
  scene.add(group);
  const fill = new THREE.HemisphereLight(0xffffff, 0x727888, 1.65);
  const key = new THREE.DirectionalLight(0xffffff, 1.8);
  key.position.set(3, 5, 6);
  scene.add(fill, key);
  let frame = 0;
  let aspect = 1;
  let radius = 1;
  const render = () => renderer.render(scene, controls.object);
  const refresh = () => {
    if (frame) return;
    frame = requestAnimationFrame(() => { frame = 0; render(); });
  };
  controls.addEventListener("change", refresh);
  const onLost = (e: Event) => { e.preventDefault(); lost(); };
  const canvas = renderer.domElement;
  canvas.addEventListener("webglcontextlost", onLost);
  const resize = () => {
    const { clientWidth: width, clientHeight: height } = host;
    if (!width || !height) return;
    aspect = width / height;
    perspective.aspect = aspect;
    perspective.updateProjectionMatrix();
    const half = radius * 1.2 / Math.min(aspect, 1);
    orthographic.left = -half * aspect;
    orthographic.right = half * aspect;
    orthographic.top = half;
    orthographic.bottom = -half;
    orthographic.updateProjectionMatrix();
    renderer.setSize(width, height, false);
    refresh();
  };
  const observer = new ResizeObserver(resize);
  observer.observe(host);
  const setView = (view: View) => {
    controls.target.set(0, 0, 0);
    const distance = radius * 1.15 / Math.sin(Math.atan(Math.tan(THREE.MathUtils.degToRad(21)) * Math.min(aspect, 1)));
    controls.object.position.copy(new THREE.Vector3(...VIEWS[view]).setLength(Math.min(25, distance)));
    controls.object.zoom = 1;
    controls.object.updateProjectionMatrix();
    controls.update();
    refresh();
  };
  const clear = () => {
    for (const mesh of group.children as THREE.Mesh<THREE.BufferGeometry, THREE.MeshPhongMaterial>[]) {
      mesh.geometry.dispose();
      mesh.material.dispose();
    }
    group.clear();
    group.position.set(0, 0, 0);
    group.scale.setScalar(1);
    refresh();
  };
  setView("reset");
  return {
    canvas, group, refresh, setView, clear,
    setGeometry(geometry: PreviewGeometry) {
      // GTA Z-up to Three Y-up, preserving handedness and the UV winding.
      for (const source of geometry.meshes) {
        const mesh = createMesh(source);
        mesh.rotation.x = -Math.PI / 2;
        group.add(mesh);
      }
      const sphere = new THREE.Box3().setFromObject(group).getBoundingSphere(new THREE.Sphere());
      const scale = 1 / Math.max(1e-8, sphere.radius);
      group.scale.setScalar(scale);
      group.position.copy(sphere.center.multiplyScalar(-scale));
      radius = Math.max(.01, sphere.radius * scale);
      resize();
      setView("reset");
    },
    configure(ortho: boolean, light: number, background: string) {
      const camera = ortho ? orthographic : perspective;
      if (camera !== controls.object) {
        camera.position.copy(controls.object.position);
        controls.object = camera;
        controls.update();
      }
      key.intensity = light * .018;
      fill.intensity = light * .0165;
      (scene.background as THREE.Color).set(background);
      refresh();
    },
    screenshot() {
      render();
      return new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, "image/png"));
    },
    dispose() {
      clear();
      observer.disconnect();
      controls.dispose();
      cancelAnimationFrame(frame);
      canvas.removeEventListener("webglcontextlost", onLost);
      renderer.dispose();
      renderer.forceContextLoss();
      canvas.remove();
    },
  };
}

function applyMaterials(runtime: ReturnType<typeof createViewer>, maps: PreviewMaterials | undefined,
  textured: boolean, normalEnabled: boolean, specularEnabled: boolean, failure: () => void) {
  const textures = new Map<string, THREE.Texture>();
  const loader = new THREE.TextureLoader();
  let active = true;
  const load = (name: string | null, color = false) => {
    const path = name ? maps?.images[name] : null;
    if (!path) return null;
    const cacheKey = String(color) + name;
    const cached = textures.get(cacheKey);
    if (cached) return cached;
    const texture = loader.load(path, () => { if (active) runtime.refresh(); }, undefined, () => { if (active) failure(); });
    texture.flipY = false;
    texture.wrapS = texture.wrapT = THREE.RepeatWrapping;
    texture.colorSpace = color ? THREE.SRGBColorSpace : THREE.NoColorSpace;
    textures.set(cacheKey, texture);
    return texture;
  };
  for (const mesh of runtime.group.children as THREE.Mesh<THREE.BufferGeometry, THREE.MeshPhongMaterial>[]) {
    const config = textured && mesh.userData.hasUv ? maps?.materials[mesh.userData.shader] : undefined;
    const material = mesh.material;
    material.map = load(config?.diffuse ?? null, true);
    material.color.set(material.map ? 0xffffff : 0xbbbec4);
    material.normalMap = normalEnabled ? load(config?.normal ?? null) : null;
    material.specularMap = specularEnabled ? load(config?.specular ?? null) : null;
    material.specular.set(material.specularMap ? 0x777777 : 0x151515);
    material.alphaTest = material.map && config?.renderBucket === 3 ? .5 : 0;
    material.transparent = !!material.map && (config?.renderBucket === 1 || config?.renderBucket === 2);
    material.depthWrite = !material.transparent;
    material.polygonOffset = config?.renderBucket === 2;
    material.polygonOffsetFactor = -1;
    material.needsUpdate = true;
  }
  runtime.refresh();
  return () => {
    active = false;
    for (const texture of textures.values()) texture.dispose();
  };
}

export default function ModelViewer({ files, variant, name, thumbnails }: {
  files: FileRow[]; variant?: number; name: string; thumbnails: ReactNode;
}) {
  const app = useApp();
  const { t } = useI18n();
  const [fileId, setFileId] = useState(files[0].id);
  const [drawableIndex, setDrawable] = useState(0);
  const [lodValue, setLod] = useState("");
  const [ortho, setOrtho] = useState(false);
  const [wireframe, setWireframe] = useState(false);
  const [textured, setTextured] = useState(true);
  const [normal, setNormal] = useState(true);
  const [specular, setSpecular] = useState(true);
  const [light, setLight] = useState(100);
  const [background, setBackground] = useState("#242932");
  const [gpuError, setGpuError] = useState("");
  const [mapError, setMapError] = useState(false);
  const host = useRef<HTMLDivElement>(null);
  const viewer = useRef<ReturnType<typeof createViewer> | null>(null);
  const file = files.find((f) => f.id === fileId) ?? files[0];
  const version = JSON.stringify([app.project?.id, app.dataVersion, file.id, file.hash]);
  const info = usePreviewRequest(version, () => api.clothingModelInfo(file.id));
  const index = Math.min(drawableIndex, Math.max((info?.value?.length ?? 0) - 1, 0));
  const draw = info?.value?.[index];
  const lod = draw?.lods.includes(lodValue) ? lodValue : draw?.lods[0];
  const geometry = usePreviewRequest(lod ? JSON.stringify([version, index, lod]) : null,
    () => api.clothingModelGeometry(file.id, index, lod!));
  const maps = usePreviewRequest(draw && textured ? JSON.stringify([version, index, variant]) : null,
    () => api.clothingModelTextures(file.id, index, variant));
  useEffect(() => {
    if (!host.current) return;
    let runtime: ReturnType<typeof createViewer>;
    try {
      runtime = createViewer(host.current, () => setGpuError("lost"));
      viewer.current = runtime;
    } catch { setGpuError("unavailable"); return; }
    return () => { viewer.current = null; runtime.dispose(); };
  }, []);
  useEffect(() => {
    const runtime = viewer.current;
    if (!runtime || !geometry?.value) return;
    runtime.setGeometry(geometry.value);
    return () => runtime.clear();
  }, [geometry?.value]);
  useEffect(() => {
    const runtime = viewer.current;
    if (!runtime || !geometry?.value) return;
    setMapError(false);
    return applyMaterials(runtime, maps?.value, textured, normal, specular, () => setMapError(true));
  }, [geometry?.value, maps?.value, textured, normal, specular]);
  useEffect(() => {
    const runtime = viewer.current;
    if (!runtime) return;
    for (const mesh of runtime.group.children as THREE.Mesh<THREE.BufferGeometry, THREE.MeshPhongMaterial>[]) {
      mesh.material.wireframe = wireframe;
    }
    runtime.refresh();
  }, [wireframe, geometry?.value]);
  useEffect(() => { viewer.current?.configure(ortho, light, background); }, [ortho, light, background]);
  useEffect(() => { viewer.current?.canvas.setAttribute("aria-label", t("preview.model")); }, [t]);

  const screenshot = async () => {
    try {
      const image = await viewer.current?.screenshot();
      if (!image) return;
      const path = await save({ defaultPath: name + ".png", filters: [{ name: "PNG", extensions: ["png"] }] });
      if (path) {
        await api.savePreviewPng(path, Array.from(new Uint8Array(await image.arrayBuffer())));
        app.notify("success", t("studio.exported"), path);
      }
    } catch (e) { app.notify("error", errorMessage(e)); }
  };
  const failure = gpuError ? t(gpuError === "lost" ? "preview.gpuLost" : "preview.gpu")
    : info?.error ?? geometry?.error ?? (draw && !lod ? t("preview.loadError") : undefined);
  const warnings = [...(geometry?.value?.warnings ?? []), ...(maps?.value?.warnings ?? [])];
  if (maps?.error || mapError) warnings.push(maps?.error ?? t("preview.loadError"));

  return <>
    <div className="preview-controls">
      {files.length > 1 && <Field label={t("preview.modelFile")}>
        <Select value={file.id} onChange={(e) => { setFileId(Number(e.target.value)); setDrawable(0); setLod(""); }}>
          {files.map((f) => <option key={f.id} value={f.id}>{f.fileName}</option>)}
        </Select>
      </Field>}
      {(info?.value?.length ?? 0) > 1 && <Field label={t("preview.drawable")}>
        <Select value={index} onChange={(e) => { setDrawable(Number(e.target.value)); setLod(""); }}>
          {info?.value?.map((d, i) => <option key={i} value={i}>{d.name}</option>)}
        </Select>
      </Field>}
      <Field label={t("preview.lod")}>
        <Select value={lod ?? ""} disabled={!lod} onChange={(e) => setLod(e.target.value)}>
          {draw?.lods.map((l) => <option key={l}>{l}</option>)}
        </Select>
      </Field>
      <Field label={t("preview.camera")}>
        <Select value={ortho ? "ortho" : "persp"} onChange={(e) => setOrtho(e.target.value === "ortho")}>
          <option value="persp">{t("preview.perspective")}</option>
          <option value="ortho">{t("preview.orthographic")}</option>
        </Select>
      </Field>
    </div>
    <div className="model-stage">
      <div className="model-canvas" ref={host} onKeyDown={(e) => {
        if (e.key === "0") viewer.current?.setView("reset");
      }} />
      {(failure || !geometry?.value) && <div className="preview-status" role="status">
        {failure ?? <Spinner size="small" label={t("preview.modelLoading")} />}
      </div>}
      {geometry?.value && textured && !maps && !failure && <div className="preview-status-corner">
        <Spinner size="tiny" label={t("preview.textureLoading")} />
      </div>}
    </div>
    <div className="preview-controls">
      {(["front", "back", "left", "right"] as const).map((view) =>
        <Button key={view} size="small" onClick={() => viewer.current?.setView(view)}>{t(`preview.${view}`)}</Button>)}
      <Button size="small" icon={<ArrowReset20Regular />} onClick={() => viewer.current?.setView("reset")}
        title={t("preview.reset")} aria-label={t("preview.reset")} />
      <Button size="small" icon={<Camera20Regular />} disabled={!!failure || !geometry?.value} onClick={() => void screenshot()}>
        {t("preview.screenshot")}
      </Button>
    </div>
    {thumbnails}
    <details className="preview-advanced">
      <summary>{t("preview.advanced")}</summary>
      <div className="preview-controls">
        <Checkbox label={t("preview.textured")} checked={textured} onChange={(_, d) => setTextured(d.checked === true)} />
        <Checkbox label={t("preview.wire")} checked={wireframe} onChange={(_, d) => setWireframe(d.checked === true)} />
        <Checkbox label={t("preview.normal")} checked={normal} disabled={!textured} onChange={(_, d) => setNormal(d.checked === true)} />
        <Checkbox label={t("preview.specular")} checked={specular} disabled={!textured} onChange={(_, d) => setSpecular(d.checked === true)} />
        <Field label={t("preview.light")}><Slider min={0} max={175} value={light} onChange={(_, d) => setLight(d.value)} /></Field>
        <Field label={t("preview.background")}><input type="color" value={background} onChange={(e) => setBackground(e.target.value)} /></Field>
      </div>
    </details>
    <div className="preview-meta muted">{t("preview.renderHint")}</div>
    {warnings.length > 0 && <details className="preview-advanced">
      <summary>{t("clothing.issues")} ({warnings.length})</summary>
      <ul>{[...new Set(warnings)].map((warning) => <li key={warning}>{warning}</li>)}</ul>
    </details>}
  </>;
}
