import { Button, Checkbox, Field, Popover, PopoverSurface, PopoverTrigger, Select, Slider, Spinner } from "@fluentui/react-components";
import { ArrowReset20Regular, Camera20Regular, Settings20Regular, ZoomIn20Regular, ZoomOut20Regular } from "@fluentui/react-icons";
import { ReactNode, useEffect, useRef, useState } from "react";
import * as THREE from "three";
import { OrbitControls } from "three/addons/controls/OrbitControls.js";
import { save, api, errorMessage, FileRow, PreviewGeometry, PreviewMaterials } from "../api";
import { useI18n } from "../i18n";
import { useApp } from "../state";
import { usePreviewRequest } from "./previewRequests";
import { decode } from "./uv";
import type { Vec } from "./decal";

/** A point on the model: position in model space, texture position and what is up on screen. */
export type Hit = { p: Vec; u: number; v: number; texture: string | null; file: number; drawable: number; up: Vec };
/** Lets the layer editor work directly on the model. Dragging turns the camera unless `down` takes the point. */
export type ModelEdit = {
  frame: { corners: Vec[]; normal: Vec } | null;
  down: (hit: Hit) => boolean;
  move: (hit: Hit) => void;
  grab: () => void;
  transform: (scale: number, turn: number) => void;
  up: () => void;
};

const VIEWS = {
  front: [0, 0, 1],
  back: [0, 0, -1],
  left: [-1, 0, 0],
  right: [1, 0, 0],
  reset: [0.45, 0.18, 1],
} as const;
type View = keyof typeof VIEWS;

export function createMesh(source: PreviewGeometry["meshes"][number], skeleton?: THREE.Skeleton) {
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
  // GTA uses map * map * intensity * pow(); Three also applies (shininess / 2 + 1) / 4.
  material.onBeforeCompile = (shader) => {
    shader.fragmentShader = shader.fragmentShader.replace("#include <lights_phong_fragment>", `#include <lights_phong_fragment>
#ifdef GTA_SPECULAR
  material.specularStrength *= specularStrength * GTA_SPECULAR * 4. / (material.specularShininess * .5 + 1.);
#endif`);
  };
  let mesh: THREE.Mesh;
  const skin = (source as typeof source & {skin?:string}).skin;
  if (skeleton && skin) {
    const packed = new Uint8Array(decode(skin));
    if (packed.length !== data.count * 8) throw Error("Skin buffer");
    const joints = new Uint8Array(data.count*4);
    const weights = new Float32Array(data.count*4);
    for(let i=0;i<packed.length;i+=8) {
      joints.set(packed.subarray(i,i+4), i/2);
      weights.set(packed.subarray(i+4,i+8), i/2);
    }
    geo.setAttribute("skinIndex", new THREE.BufferAttribute(joints,4));
    geo.setAttribute("skinWeight", new THREE.BufferAttribute(weights,4));
    const skinned = new THREE.SkinnedMesh(geo,material);
    skinned.bindMode = THREE.DetachedBindMode;
    skinned.bind(skeleton, new THREE.Matrix4());
    skinned.normalizeSkinWeights();
    skinned.frustumCulled = false;
    mesh = skinned;
  } else mesh = new THREE.Mesh(geo, material);
  mesh.userData = { shader: source.shader, hasUv: source.hasUv };
  return mesh;
}

export function createViewer(host: HTMLDivElement, lost: () => void, transparent = false) {
  const renderer = new THREE.WebGLRenderer({ antialias: true, alpha: transparent, powerPreference: "high-performance" });
  renderer.setPixelRatio(transparent ? 1 : Math.min(window.devicePixelRatio || 1, 1.5));
  renderer.domElement.tabIndex = 0;
  renderer.domElement.setAttribute("role", "img");
  host.append(renderer.domElement);
  const scene = new THREE.Scene();
  scene.background = transparent ? null : new THREE.Color("#242932");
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
  let halfSize = new THREE.Vector3(.5, .5, .5);
  let onFrame = () => {};
  const render = () => { renderer.render(scene, controls.object); onFrame(); };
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
    const half = halfSize.length() * 1.08 / Math.min(aspect, 1);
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
  const setView = (view: View, minimum = 0, evenLight = transparent) => {
    controls.target.set(0, 0, 0);
    const direction = new THREE.Vector3(...VIEWS[view]).normalize();
    // Product images light every side alike, the interactive view keeps a fixed light.
    if (evenLight) key.position.set(3, 5, 6).applyAxisAngle(new THREE.Vector3(0, 1, 0), Math.atan2(direction.x, direction.z));
    const right = new THREE.Vector3(0, 1, 0).cross(direction).normalize();
    const up = direction.clone().cross(right);
    const vertical = Math.tan(THREE.MathUtils.degToRad(perspective.fov / 2));
    let distance = minimum;
    for (const x of [-halfSize.x, halfSize.x]) {
      for (const y of [-halfSize.y, halfSize.y]) {
        for (const z of [-halfSize.z, halfSize.z]) {
          const corner = new THREE.Vector3(x, y, z);
          const projection = Math.max(Math.abs(corner.dot(up)) / vertical, Math.abs(corner.dot(right)) / (vertical * aspect));
          distance = Math.max(distance, corner.dot(direction) + projection * 1.15);
        }
      }
    }
    controls.object.position.copy(direction.setLength(THREE.MathUtils.clamp(distance, .12, 25)));
    controls.object.zoom = 1;
    controls.object.updateProjectionMatrix();
    controls.update();
    refresh();
    return distance;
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
    canvas, group, refresh, setView, clear, controls,
    setOnFrame(f: () => void) { onFrame = f; },
    pick(clientX: number, clientY: number) {
      const box = canvas.getBoundingClientRect(), camera = controls.object;
      const x = (clientX - box.left) / box.width * 2 - 1, y = 1 - (clientY - box.top) / box.height * 2;
      if (Math.abs(x) > 1 || Math.abs(y) > 1) return null;
      const ray = new THREE.Raycaster();
      ray.setFromCamera(new THREE.Vector2(x, y), camera);
      const hit = ray.intersectObjects(group.children.filter((m) => m.visible), false)[0];
      if (!hit?.uv) return null;
      const turn = hit.object.getWorldQuaternion(new THREE.Quaternion()).invert();
      return {
        p: hit.object.worldToLocal(hit.point.clone()).toArray() as Vec, u: hit.uv.x, v: hit.uv.y,
        shader: hit.object.userData.shader as number,
        up: new THREE.Vector3(0, 1, 0).applyQuaternion(camera.quaternion).applyQuaternion(turn).toArray() as Vec,
      };
    },
    /** Model space to pixels within the canvas, null when the surface there faces away. */
    project(points: Vec[], normal: Vec) {
      const mesh = group.children[0], camera = controls.object;
      if (!mesh) return null;
      const world = points.map((p) => mesh.localToWorld(new THREE.Vector3(...p)));
      const facing = new THREE.Vector3(...normal).transformDirection(mesh.matrixWorld);
      const towards = camera instanceof THREE.OrthographicCamera ? camera.position.clone().sub(controls.target) : camera.position.clone().sub(world[0]);
      if (facing.dot(towards) <= 0) return null;
      return world.map((p) => { p.project(camera); return [(p.x + 1) / 2 * canvas.clientWidth, (1 - p.y) / 2 * canvas.clientHeight]; });
    },
    focusSegment(segment:number[][]){
      const midpoint=new THREE.Vector3().fromArray(segment[0]).lerp(new THREE.Vector3().fromArray(segment[1]),.5);
      midpoint.applyAxisAngle(new THREE.Vector3(1,0,0),-Math.PI/2);
      const target=group.localToWorld(midpoint);
      controls.object.position.add(target.clone().sub(controls.target));
      controls.target.copy(target);
      controls.update();
      refresh();
    },
    zoomBy(factor: number) {
      const camera = controls.object;
      if (camera instanceof THREE.OrthographicCamera) {
        camera.zoom = THREE.MathUtils.clamp(camera.zoom * factor, controls.minZoom, controls.maxZoom);
        camera.updateProjectionMatrix();
      } else {
        const offset = camera.position.clone().sub(controls.target);
        const distance = THREE.MathUtils.clamp(offset.length() / factor, controls.minDistance, controls.maxDistance);
        camera.position.copy(controls.target).add(offset.setLength(distance));
      }
      controls.update();
      refresh();
    },
    setGeometry(geometry: PreviewGeometry, skeleton?: THREE.Skeleton) {
      // GTA Z-up to Three Y-up, preserving handedness and the UV winding.
      for (const source of geometry.meshes) {
        const mesh = createMesh(source, skeleton);
        mesh.rotation.x = -Math.PI / 2;
        group.add(mesh);
      }
      const bounds = new THREE.Box3().setFromObject(group);
      const sphere = bounds.getBoundingSphere(new THREE.Sphere());
      const scale = 1 / Math.max(1e-8, sphere.radius);
      group.scale.setScalar(scale);
      group.position.copy(sphere.center.multiplyScalar(-scale));
      halfSize = bounds.getSize(new THREE.Vector3()).multiplyScalar(scale / 2);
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
      (scene.background as THREE.Color | null)?.set(background);
      refresh();
    },
    snapshot() {
      render();
      const copy = document.createElement("canvas");
      copy.width = canvas.width;
      copy.height = canvas.height;
      copy.getContext("2d")!.drawImage(canvas, 0, 0);
      return copy;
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

type Maps = Omit<PreviewMaterials, "images"> & { images: Record<string, string | HTMLCanvasElement> };
export function applyMaterials(runtime: { group: THREE.Group; refresh: () => void }, maps: Maps | undefined,
  textured: boolean, normalEnabled: boolean, specularEnabled: boolean, failure: () => void, children = runtime.group.children, manager?: THREE.LoadingManager) {
  const textures = new Map<string, THREE.Texture>();
  const loader = new THREE.TextureLoader(manager);
  let active = true;
  const load = (name: string | null, color = false) => {
    const path: string | HTMLCanvasElement | null | undefined = name ? maps?.images[name] : null;
    if (!path) return null;
    const cacheKey = String(color) + name;
    const cached = textures.get(cacheKey);
    if (cached) return cached;
    const texture = typeof path !== "string" ? new THREE.CanvasTexture(path) : loader.load(path, () => { if (active) runtime.refresh(); }, undefined, () => { if (active) failure(); });
    texture.flipY = false;
    texture.wrapS = texture.wrapT = THREE.RepeatWrapping;
    texture.colorSpace = color ? THREE.SRGBColorSpace : THREE.NoColorSpace;
    textures.set(cacheKey, texture);
    return texture;
  };
  for (const mesh of children as THREE.Mesh<THREE.BufferGeometry, THREE.MeshPhongMaterial>[]) {
    const config = textured && mesh.userData.hasUv ? maps?.materials[mesh.userData.shader] : undefined;
    const material = mesh.material;
    material.map = load(config?.diffuse ?? null, true);
    material.color.set(material.map ? 0xffffff : 0xbbbec4);
    material.normalMap = normalEnabled ? load(config?.normal ?? null) : null;
    material.specularMap = specularEnabled ? load(config?.specular ?? null) : null;
    const stored = material.specularMap && config?.specularIntensity != null && config.specularFalloff != null;
    // White disables Three's Fresnel term, the strength comes from GTA_SPECULAR.
    material.specular.set(stored ? 0xffffff : material.specularMap ? 0x777777 : 0x151515);
    material.defines = stored ? { GTA_SPECULAR: config!.specularIntensity!.toFixed(6) } : {};
    material.shininess = mesh.userData.gloss = stored ? Math.max(1, config!.specularFalloff!) : 12;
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

export default function ModelViewer({ files, variant, name, thumbnails, popoverMount, overlay, edit, pick, onReady }: {
  /** The model is loaded and shows its textures. */
  onReady?: (viewer: ReturnType<typeof createViewer>) => void;
  /** Replaces a texture live. A new `version` uploads the canvas again. */
  overlay?: { name: string; image: HTMLCanvasElement; version: number };
  edit?: ModelEdit;
  pick?: React.RefObject<((x: number, y: number) => Hit | null) | null>;
  files: FileRow[]; variant?: number; name: string; thumbnails: ReactNode;
  popoverMount?: HTMLElement | null;
}) {
  const app = useApp();
  const { t, lang } = useI18n();
  const de = lang === "de";
  const [shader, selectShader] = useState(0);
  const [compare, setCompare] = useState(false);
  type Trial = { hidden?: boolean; tint?: string; gloss?: number; opacity?: number; cutoff?: number };
  const [trials, changeTrials] = useState<Record<number,Trial>>({});
  const trial = trials[shader] ?? {};
  function adjust(change:Trial) {
    setCompare(false);
    changeTrials(previous=>({...previous,[shader]:{...previous[shader],...change}}));
  }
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
  useEffect(()=>{selectShader(0);changeTrials({});setCompare(false)},[version,index,lod,variant]);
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
    let bound: Maps | undefined = maps?.value;
    if (bound && overlay) {
      const images = {...bound.images};
      const targets = bound.materials.filter(m=>m.externalDiffuse===overlay.name && m.diffuse);
      if(!targets.length)setMapError(true);
      for(const m of targets)images[m.diffuse!]=overlay.image;
      bound={...bound,images};
    }
    const undo = applyMaterials(runtime, bound, textured, normal, specular, () => setMapError(true));
    if (bound) onReady?.(runtime);
    return undo;
  }, [geometry?.value, maps?.value, textured, normal, specular, overlay?.image, overlay?.name]);
  useEffect(() => {
    const runtime = viewer.current;
    if (!runtime || !overlay) return;
    for (const mesh of runtime.group.children as THREE.Mesh<THREE.BufferGeometry, THREE.MeshPhongMaterial>[]) {
      if (mesh.material.map?.image === overlay.image) mesh.material.map!.needsUpdate = true;
    }
    runtime.refresh();
  }, [overlay?.version]);

  const frame = useRef<SVGSVGElement>(null);
  const hitAt = (x: number, y: number): Hit | null => {
    const hit = viewer.current?.pick(x, y);
    return hit ? { ...hit, texture: maps?.value?.materials[hit.shader]?.externalDiffuse ?? null, file: file.id, drawable: index } : null;
  };
  const latest = useRef({ edit, hitAt });
  latest.current = { edit, hitAt };
  if (pick) pick.current = hitAt;
  const drawFrame = () => {
    const svg = frame.current, shape = latest.current.edit?.frame;
    if (!svg) return;
    const c = shape && viewer.current?.project(shape.corners, shape.normal);
    svg.style.display = c ? "" : "none";
    if (!c) return;
    const top = [(c[0][0] + c[1][0]) / 2, (c[0][1] + c[1][1]) / 2], middle = [(c[0][0] + c[2][0]) / 2, (c[0][1] + c[2][1]) / 2];
    const length = Math.hypot(top[0] - middle[0], top[1] - middle[1]) || 1;
    const knob = [0, 1].map((i) => top[i] + (top[i] - middle[i]) / length * 24);
    svg.querySelector("polygon")!.setAttribute("points", c.map((p) => p.join()).join(" "));
    const line = svg.querySelector("line")!;
    line.setAttribute("x1", String(top[0])); line.setAttribute("y1", String(top[1]));
    line.setAttribute("x2", String(knob[0])); line.setAttribute("y2", String(knob[1]));
    svg.querySelectorAll("circle").forEach((e, i) => {
      const [x, y] = i ? c[i - 1] : knob;
      e.setAttribute("cx", String(x)); e.setAttribute("cy", String(y));
    });
    svg.dataset.middle = middle.join();
  };
  useEffect(drawFrame, [edit?.frame]);
  useEffect(() => {
    const element = host.current, runtime = viewer.current;
    if (!element || !runtime || !edit) return;
    runtime.setOnFrame(drawFrame);
    let dragging = false;
    const down = (e: PointerEvent) => {
      if (e.button !== 0 || e.target !== runtime.canvas) return;
      const hit = latest.current.hitAt(e.clientX, e.clientY);
      if (!hit || !latest.current.edit?.down(hit)) return;
      e.stopPropagation(); // the camera stays still
      dragging = true;
      runtime.canvas.setPointerCapture(e.pointerId);
    };
    const move = (e: PointerEvent) => {
      if (!dragging) return;
      e.stopPropagation();
      const hit = latest.current.hitAt(e.clientX, e.clientY);
      if (hit) latest.current.edit?.move(hit);
    };
    const end = () => { if (dragging) { dragging = false; latest.current.edit?.up(); } };
    element.addEventListener("pointerdown", down, true);
    element.addEventListener("pointermove", move, true);
    element.addEventListener("lostpointercapture", end, true);
    return () => {
      element.removeEventListener("pointerdown", down, true);
      element.removeEventListener("pointermove", move, true);
      element.removeEventListener("lostpointercapture", end, true);
    };
  }, [!!edit]);
  const handle = useRef<{ length: number; angle: number; turn: boolean } | null>(null);
  const reach = (e: React.PointerEvent) => {
    const box = frame.current!.getBoundingClientRect(), [x, y] = frame.current!.dataset.middle!.split(",").map(Number);
    return { length: Math.hypot(e.clientX - box.left - x, e.clientY - box.top - y) || 1, angle: Math.atan2(e.clientY - box.top - y, e.clientX - box.left - x) };
  };
  const handles = (turn: boolean) => ({
    onPointerDown: (e: React.PointerEvent) => {
      if (e.button !== 0) return;
      e.currentTarget.setPointerCapture(e.pointerId);
      handle.current = { ...reach(e), turn };
      edit!.grab();
    },
    onPointerMove: (e: React.PointerEvent) => {
      const start = handle.current;
      if (!start) return;
      const now = reach(e);
      edit!.transform(start.turn ? 1 : now.length / start.length, start.turn ? (now.angle - start.angle) * 180 / Math.PI : 0);
    },
    onLostPointerCapture: () => { if (handle.current) { handle.current = null; edit!.up(); } },
  });
  useEffect(() => {
    const runtime = viewer.current;
    if (!runtime) return;
    for (const mesh of runtime.group.children as THREE.Mesh<THREE.BufferGeometry, THREE.MeshPhongMaterial>[]) {
      mesh.material.wireframe = wireframe;
    }
    runtime.refresh();
  }, [wireframe, geometry?.value]);
  const configs = maps?.value?.materials;
  const config = configs?.[shader];
  useEffect(()=>{
    const runtime=viewer.current;
    if(!runtime||!geometry?.value)return;
    for(const mesh of runtime.group.children as THREE.Mesh<THREE.BufferGeometry, THREE.MeshPhongMaterial>[]){
      const m=mesh.material;
      const bucket=configs?.[mesh.userData.shader]?.renderBucket;
      const change=compare||!textured?undefined:trials[mesh.userData.shader];
      mesh.visible=!change?.hidden;
      m.color.set(change?.tint??(m.map?0xffffff:0xbbbec4));
      m.shininess=change?.gloss??mesh.userData.gloss??12;
      m.opacity=(change?.opacity??100)/100;
      m.alphaTest=change?.cutoff!==undefined?change.cutoff/100:(m.map && bucket===3 ? 0.5 : 0);
      m.transparent=m.opacity<1||!!m.map&&(bucket===1||bucket===2);
      m.depthWrite=!m.transparent;
      m.needsUpdate=true;
    }
    runtime.refresh();
  },[geometry?.value,configs,trials,compare,textured,normal,specular,overlay?.image,overlay?.name]);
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

  const modelOptions = <div className="preview-controls">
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
      {(draw?.lods.length ?? 0) > 1 && <Field label={t("preview.lod")}>
        <Select value={lod ?? ""} disabled={!lod} onChange={(e) => setLod(e.target.value)}>
          {draw?.lods.map((l) => <option key={l}>{l}</option>)}
        </Select>
      </Field>}
      <Field label={t("preview.camera")}>
        <Select value={ortho ? "ortho" : "persp"} onChange={(e) => setOrtho(e.target.value === "ortho")}>
          <option value="persp">{t("preview.perspective")}</option>
          <option value="ortho">{t("preview.orthographic")}</option>
        </Select>
      </Field>
    </div>;

  const ready = !!geometry?.value && !failure;
  return <>
    <div className="model-stage">
      <div className="model-canvas" ref={host} onKeyDown={(e) => {
        if (e.key === "0") viewer.current?.setView("reset");
        if (e.key === "+" || e.key === "=") viewer.current?.zoomBy(1.2);
        if (e.key === "-") viewer.current?.zoomBy(1 / 1.2);
      }} />
      {edit && <svg className="model-frame" ref={frame} style={{ display: "none" }}>
        <polygon /><line />
        <circle r="7" className="turn" data-testid="turn" {...handles(true)}><title>{de ? "Drehen" : "Rotate"}</title></circle>
        {[0, 1, 2, 3].map((i) => <circle key={i} r="6" data-testid="resize" {...handles(false)}><title>{de ? "Größe ändern" : "Resize"}</title></circle>)}
      </svg>}
      {(failure || !geometry?.value) && <div className="preview-status" role="status">
        {failure ?? <Spinner size="small" label={t("preview.modelLoading")} />}
      </div>}
      {geometry?.value && textured && !maps && !failure && <div className="preview-status-corner">
        <Spinner size="tiny" label={t("preview.textureLoading")} />
      </div>}
    </div>
    <div className="model-toolbar">
      <div className="model-tool-group" role="group" aria-label={t("preview.viewDirection")}>
      {(["front", "back", "left", "right"] as const).map((view) =>
        <Button key={view} size="small" disabled={!ready} onClick={() => viewer.current?.setView(view)}>{t(`preview.${view}`)}</Button>)}
      </div>
      <div className="model-tool-group" role="group" aria-label={t("preview.zoom")}>
        <Button size="small" icon={<ZoomOut20Regular />} disabled={!ready} onClick={() => viewer.current?.zoomBy(1 / 1.2)}
          aria-label={t("preview.zoomOut")} title={t("preview.zoomOut")} />
        <Button size="small" icon={<ZoomIn20Regular />} disabled={!ready} onClick={() => viewer.current?.zoomBy(1.2)}
          aria-label={t("preview.zoomIn")} title={t("preview.zoomIn")} />
        <Button size="small" icon={<ArrowReset20Regular />} disabled={!ready} onClick={() => viewer.current?.setView("reset")}
          title={t("preview.reset")} aria-label={t("preview.reset")} />
      </div>
      <div className="model-tool-group model-secondary-actions">
        <Button size="small" icon={<Camera20Regular />} disabled={!ready} onClick={() => void screenshot()}
          aria-label={t("preview.screenshot")} title={t("preview.screenshot")} />
        <Popover positioning="above-end" mountNode={popoverMount}>
          <PopoverTrigger disableButtonEnhancement>
            <Button size="small" icon={<Settings20Regular />} aria-label={t("preview.advanced")} title={t("preview.advanced")} />
          </PopoverTrigger>
          <PopoverSurface className="model-options">
            {modelOptions}
            <div className="preview-controls">
              <Checkbox label={t("preview.textured")} checked={textured} onChange={(_, d) => setTextured(d.checked === true)} />
              <Checkbox label={t("preview.wire")} checked={wireframe} onChange={(_, d) => setWireframe(d.checked === true)} />
              <Checkbox label={t("preview.normal")} checked={normal} disabled={!textured} onChange={(_, d) => setNormal(d.checked === true)} />
              <Checkbox label={t("preview.specular")} checked={specular} disabled={!textured} onChange={(_, d) => setSpecular(d.checked === true)} />
              <Field label={t("preview.light")}><Slider min={0} max={175} value={light} onChange={(_, d) => setLight(d.value)} /></Field>
              <Field label={t("preview.background")}><input type="color" value={background} onChange={(e) => setBackground(e.target.value)} /></Field>
            </div>
            {config&&<details>
              <summary>{de?"Materialtest · nur Vorschau":"Material test · preview only"}</summary>
              <Field label="Shader"><Select value={String(shader)} onChange={(_,d)=>selectShader(Number(d.value))}>
                {configs?.map((m,i)=><option value={i} key={i}>{i+1} · {m.name}</option>)}
              </Select></Field>
              <div style={{overflowWrap:"anywhere",fontSize:12}}>
                <div>Diffuse · {config.externalDiffuse??config.diffuse??"–"}</div>
                <div>Normal · {config.normal??"–"}</div>
                <div>Specular · {config.specular??"–"}</div>
              </div>
              <Checkbox checked={!!trial.hidden} label={de?"Material ausblenden":"Hide material"} onChange={()=>adjust({hidden:!trial.hidden})}/>
              <input aria-label={de?"Farbe":"Color"} type="color" value={trial.tint??"#ffffff"} onChange={e=>adjust({tint:e.target.value})}/>
              <Field label={de?"Glanz":"Shininess"}><Slider min={1} max={128} value={trial.gloss??(config?.specular?Math.min(128,config.specularFalloff??12):12)} onChange={(_,d)=>adjust({gloss:d.value})}/></Field>
              <Field label={de?"Deckkraft":"Opacity"}><Slider value={trial.opacity??100} onChange={(_,d)=>adjust({opacity:d.value})}/></Field>
              <Field label="Alpha"><Slider value={trial.cutoff??(config.renderBucket===3?50:0)} onChange={(_,d)=>adjust({cutoff:d.value})}/></Field>
              <Checkbox checked={compare} label="Original" onChange={()=>setCompare(!compare)}/>
              <Button size="small" onClick={()=>{changeTrials({});setCompare(false)}}>{de?"Alle zurücksetzen":"Reset all"}</Button>
            </details>}
            <p className="preview-meta muted">{t("preview.renderHint")}</p>
          </PopoverSurface>
        </Popover>
      </div>
    </div>
    {thumbnails}
    {warnings.length > 0 && <details className="preview-advanced">
      <summary>{t("clothing.issues")} ({warnings.length})</summary>
      <ul>{[...new Set(warnings)].map((warning) => <li key={warning}>{warning}</li>)}</ul>
    </details>}
  </>;
}
