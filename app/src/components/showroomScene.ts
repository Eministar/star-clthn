import * as THREE from "three";
import { OrbitControls } from "three/addons/controls/OrbitControls.js";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";
import { PreviewGeometry } from "../api";
import { createMesh } from "./ModelViewer";

// Measures from showroom/build_room.py (Blender y = -z here).
const STAGE = { width: 6, depth: 1.8, top: .22, z: -.25 };
const WALL_Z = -2.03;
const LOGO = { width: 3.7, height: 1.05, y: 2.85 };
export const PICTURE = { width: 3840, height: 2160 };

export type Garment = { group: THREE.Group; holder: THREE.Group; size: THREE.Vector3 };

/** The room built and lit in Blender (light is baked into one image) plus live-lit garments. */
export async function createShowroom(host: HTMLDivElement, lost: () => void) {
  const texture = new THREE.TextureLoader().loadAsync(new URL("../assets/showroom.jpg", import.meta.url).href);
  const [map, gltf] = await Promise.all([texture, new GLTFLoader().loadAsync(new URL("../assets/showroom.glb", import.meta.url).href)]);
  const renderer = new THREE.WebGLRenderer({ antialias: true, powerPreference: "high-performance" });
  renderer.shadowMap.enabled = true;
  const canvas = renderer.domElement;
  canvas.tabIndex = 0;
  canvas.setAttribute("role", "img");
  host.append(canvas);

  const scene = new THREE.Scene();
  const camera = new THREE.PerspectiveCamera(32, 16 / 9, .1, 40);
  map.flipY = false;
  map.colorSpace = THREE.SRGBColorSpace;
  map.anisotropy = renderer.capabilities.getMaxAnisotropy();
  const wallMaterial = new THREE.MeshBasicMaterial({ map });
  const floorMaterial = new THREE.MeshBasicMaterial({ map, transparent: true, opacity: .82 });
  gltf.scene.traverse((o) => {
    if (o instanceof THREE.Mesh) o.material = o.name === "floor" ? floorMaterial : wallMaterial;
  });
  // Polished floor: the room once more upside down, seen through the slightly transparent floor.
  const mirror = gltf.scene.getObjectByName("room")!.clone();
  mirror.scale.y = -1;
  scene.add(gltf.scene, mirror);

  const key = new THREE.DirectionalLight(0xfff1e2, 2.1);
  key.position.set(1.4, 5, 4);
  key.target.position.set(0, .8, STAGE.z);
  key.castShadow = true;
  key.shadow.mapSize.set(2048, 2048);
  key.shadow.radius = 6;
  key.shadow.normalBias = .02;
  Object.assign(key.shadow.camera, { left: -3.4, right: 3.4, top: 2.5, bottom: -2.5, near: .5, far: 12 });
  const rim = new THREE.DirectionalLight(0xffc48a, .9);
  rim.position.set(-4, 3, -2);
  const front = new THREE.DirectionalLight(0xdfe8ff, .7);
  front.position.set(-1.5, 1.4, 6);
  scene.add(key, key.target, rim, front, new THREE.HemisphereLight(0xffffff, 0x5c5550, 1.05));
  const shadow = new THREE.Mesh(new THREE.PlaneGeometry(STAGE.width, STAGE.depth), new THREE.ShadowMaterial({ opacity: .5 }));
  shadow.rotation.x = -Math.PI / 2;
  shadow.position.set(0, STAGE.top + .002, STAGE.z);
  shadow.receiveShadow = true;
  scene.add(shadow);

  const steel = new THREE.MeshPhongMaterial({ color: 0x1b1b1d, shininess: 60, specular: 0x555555 });
  const sign = new THREE.Mesh(new THREE.PlaneGeometry(1, 1), new THREE.MeshBasicMaterial({ transparent: true }));
  sign.position.set(0, LOGO.y, WALL_Z);
  sign.visible = false;
  scene.add(sign);

  let frame = 0;
  const render = () => renderer.render(scene, camera);
  const refresh = () => { frame ||= requestAnimationFrame(() => { frame = 0; render(); }); };
  const controls = new OrbitControls(camera, canvas);
  controls.enablePan = false;
  controls.minDistance = 1.6;
  controls.maxDistance = 6.7;
  controls.minAzimuthAngle = -.55;
  controls.maxAzimuthAngle = .55;
  controls.minPolarAngle = 1.2;
  controls.maxPolarAngle = 1.62;
  controls.addEventListener("change", refresh);
  const resetView = () => {
    controls.target.set(0, 1.5, STAGE.z);
    camera.position.set(0, 1.6, 6.4);
    controls.update();
    refresh();
  };
  const resize = () => {
    if (!host.clientWidth || !host.clientHeight) return;
    renderer.setPixelRatio(window.devicePixelRatio || 1);
    renderer.setSize(host.clientWidth, host.clientHeight, false);
    render(); // resizing clears the canvas; drawing in the same frame avoids flicker
  };
  const observer = new ResizeObserver(resize);
  observer.observe(host);
  const onLost = (e: Event) => { e.preventDefault(); lost(); };
  canvas.addEventListener("webglcontextlost", onLost);
  resetView();

  return {
    canvas, refresh, resetView,
    addGarment(geometry: PreviewGeometry): Garment {
      const group = new THREE.Group();
      for (const source of geometry.meshes) {
        const mesh = createMesh(source);
        mesh.rotation.x = -Math.PI / 2;
        mesh.castShadow = mesh.receiveShadow = true;
        group.add(mesh);
      }
      const box = new THREE.Box3().setFromObject(group);
      group.position.copy(box.getCenter(new THREE.Vector3()).negate());
      const holder = new THREE.Group();
      holder.add(new THREE.Group().add(group));
      scene.add(holder);
      return { group, holder, size: box.getSize(new THREE.Vector3()) };
    },
    removeGarment({ group, holder }: Garment) {
      for (const mesh of group.children as THREE.Mesh<THREE.BufferGeometry, THREE.Material>[]) {
        mesh.geometry.dispose();
        mesh.material.dispose();
      }
      holder.children[1]?.traverse((o) => { if (o instanceof THREE.Mesh) o.geometry.dispose(); });
      scene.remove(holder);
      refresh();
    },
    /** Puts a garment on its stand at place `index` of `count`, scaled to fill that place. */
    place({ holder, size }: Garment, index: number, count: number, back: boolean) {
      const slot = Math.min(1.7, (STAGE.width - .3) / count);
      const scale = Math.min(slot * .92 / size.x, 1.5 / size.y, 1.2 / size.z);
      const [model, oldStand] = holder.children;
      const height = 1.2;
      model.scale.setScalar(scale);
      model.position.y = height;
      model.rotation.y = back ? Math.PI : 0;
      holder.position.set((index - (count - 1) / 2) * slot, 0, STAGE.z);
      if (!oldStand) {
        const top = height + size.y * scale * .3; // above the crotch of trousers, below any neckline
        const pole = new THREE.Mesh(new THREE.CylinderGeometry(.014, .014, top - STAGE.top), steel);
        pole.position.y = (top + STAGE.top) / 2;
        const foot = new THREE.Mesh(new THREE.CylinderGeometry(.17, .18, .02, 48), steel);
        foot.position.y = STAGE.top + .01;
        const stand = new THREE.Group().add(pole, foot);
        stand.children.forEach((o) => { o.castShadow = true; });
        holder.add(stand);
      }
      refresh();
    },
    setLogo(image: HTMLCanvasElement) {
      const material = sign.material;
      material.map?.dispose();
      material.map = new THREE.CanvasTexture(image);
      material.map.colorSpace = THREE.SRGBColorSpace;
      material.map.anisotropy = map.anisotropy;
      material.needsUpdate = true;
      const scale = Math.min(LOGO.width / image.width, LOGO.height / image.height);
      sign.scale.set(image.width * scale, image.height * scale, 1);
      sign.visible = true;
      refresh();
    },
    async picture() {
      renderer.setPixelRatio(1);
      renderer.setSize(PICTURE.width, PICTURE.height, false);
      render();
      const blob = new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, "image/png"));
      try { return await blob; } finally { resize(); }
    },
    dispose() {
      observer.disconnect();
      controls.dispose();
      cancelAnimationFrame(frame);
      canvas.removeEventListener("webglcontextlost", onLost);
      map.dispose();
      sign.material.map?.dispose();
      renderer.dispose();
      renderer.forceContextLoss();
      canvas.remove();
    },
  };
}

export type Showroom = Awaited<ReturnType<typeof createShowroom>>;
