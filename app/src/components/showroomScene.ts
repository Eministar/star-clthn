import * as THREE from "three";
import { OrbitControls } from "three/addons/controls/OrbitControls.js";
import { ConvexGeometry } from "three/addons/geometries/ConvexGeometry.js";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";
import { PreviewGeometry } from "../api";
import { createMesh } from "./ModelViewer";

// Measures from showroom/build_room.py (Blender y = -z here).
const STAGE = { width: 6, depth: 1.8, top: .22, z: -.25 };
const WALL_Z = -2.03;
const LOGO = { width: 3.7, height: 1.05, y: 2.85 };
export const PICTURE = { width: 3840, height: 2160 };

export type Garment = { group: THREE.Group; holder: THREE.Group; size: THREE.Vector3 };

type Light = [color: number, intensity: number];
type Room = { map: URL; model: URL; floor: number; key: Light; rim: Light; front: Light; sky: Light };
/** Rooms from showroom/build_room.py with the live light that matches their baked light. */
export const ROOMS = {
  store: {
    map: new URL("../assets/showroom.jpg", import.meta.url), model: new URL("../assets/showroom.glb", import.meta.url),
    floor: .82, key: [0xfff1e2, 2.1], rim: [0xffc48a, .9], front: [0xdfe8ff, .7], sky: [0xffffff, 1.05],
  },
  agency: {
    map: new URL("../assets/showroom-agency.jpg", import.meta.url), model: new URL("../assets/showroom-agency.glb", import.meta.url),
    floor: .74, key: [0xffefdc, 2.3], rim: [0xffcf95, 1.1], front: [0xfff4e6, .8], sky: [0xffffff, 1.1],
  },
  locker: {
    map: new URL("../assets/showroom-locker.jpg", import.meta.url), model: new URL("../assets/showroom-locker.glb", import.meta.url),
    floor: .88, key: [0xeaf3ff, 2.1], rim: [0xbfdcff, .9], front: [0xe6f0ff, .8], sky: [0xf2f8ff, 1.3],
  },
  boutique: {
    map: new URL("../assets/showroom-boutique.jpg", import.meta.url), model: new URL("../assets/showroom-boutique.glb", import.meta.url),
    floor: .92, key: [0xfff3e4, 2.2], rim: [0xffdfb8, .9], front: [0xfff8ee, .9], sky: [0xfffaf2, 1.5],
  },
  street: {
    map: new URL("../assets/showroom-street.jpg", import.meta.url), model: new URL("../assets/showroom-street.glb", import.meta.url),
    floor: .62, key: [0xe6ecff, 2.2], rim: [0xff3d92, 1.8], front: [0x59c6ff, .9], sky: [0xdfe6ff, .85],
  },
} satisfies Record<string, Room>;
export type RoomName = keyof typeof ROOMS;

/** Upper points of a necklace, or null: a small, wide open loop with hardly any surface. */
function necklace(group: THREE.Group) {
  group.updateWorldMatrix(true, true);
  const box = new THREE.Box3().setFromObject(group), size = box.getSize(new THREE.Vector3());
  if (size.x < .12 || size.x > .35 || size.y < .12 || size.z < .08) return null;
  const points: THREE.Vector3[] = [], triangle = new THREE.Triangle();
  let area = 0;
  for (const mesh of group.children as THREE.Mesh[]) {
    const position = mesh.geometry.getAttribute("position"), index = mesh.geometry.index!;
    const corner = (i: number, target: THREE.Vector3) => target.fromBufferAttribute(position, index.getX(i)).applyMatrix4(mesh.matrixWorld);
    for (let i = 0; i < index.count; i += 3) {
      corner(i, triangle.a); corner(i + 1, triangle.b); corner(i + 2, triangle.c);
      const part = triangle.getArea();
      area += part;
      if (part) for (const p of [triangle.a, triangle.b, triangle.c]) if (p.y > box.min.y + size.y * .4) points.push(p.clone());
    }
  }
  return area < .5 * (size.x * size.y + size.x * size.z + size.y * size.z) ? points : null;
}

/** Display block that fills the loop of a necklace. */
function bust(points: THREE.Vector3[]) {
  const box = new THREE.Box3().setFromPoints(points), mid = box.getCenter(new THREE.Vector3());
  const width = box.max.x - box.min.x, height = box.max.y - box.min.y;
  const hull = points.map((p) => new THREE.Vector3(mid.x + (p.x - mid.x) * .95, p.y - height * .03, mid.z + (p.z - mid.z) * .95 - height * .03));
  const front = box.max.z - height * .1, bottom = box.min.y - height * .8;
  for (const x of [-.32, .32]) for (const z of [box.min.z + height * .05, front]) hull.push(new THREE.Vector3(mid.x + x * width, bottom, z));
  return { geometry: new ConvexGeometry(hull), bottom };
}

/** The room built and lit in Blender (light is baked into one image) plus live-lit garments. */
export async function createShowroom(host: HTMLDivElement, lost: () => void, name: RoomName = "store") {
  const look = ROOMS[name];
  const [map, gltf] = await Promise.all([new THREE.TextureLoader().loadAsync(look.map.href), new GLTFLoader().loadAsync(look.model.href)]);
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
  const floorMaterial = new THREE.MeshBasicMaterial({ map, transparent: true, opacity: look.floor });
  gltf.scene.traverse((o) => {
    if (o instanceof THREE.Mesh) o.material = o.name === "floor" ? floorMaterial : wallMaterial;
  });
  // Polished floor: the room once more upside down, seen through the slightly transparent floor.
  const mirror = gltf.scene.getObjectByName("room")!.clone();
  mirror.scale.y = -1;
  scene.add(gltf.scene, mirror);

  const key = new THREE.DirectionalLight(...look.key);
  key.position.set(1.4, 5, 4);
  key.target.position.set(0, .8, STAGE.z);
  key.castShadow = true;
  key.shadow.mapSize.set(2048, 2048);
  key.shadow.radius = 6;
  key.shadow.normalBias = .02;
  Object.assign(key.shadow.camera, { left: -3.4, right: 3.4, top: 2.5, bottom: -2.5, near: .5, far: 12 });
  const rim = new THREE.DirectionalLight(...look.rim);
  rim.position.set(-4, 3, -2);
  const front = new THREE.DirectionalLight(...look.front);
  front.position.set(-1.5, 1.4, 6);
  scene.add(key, key.target, rim, front, new THREE.HemisphereLight(look.sky[0], 0x5c5550, look.sky[1]));
  const shadow = new THREE.Mesh(new THREE.PlaneGeometry(STAGE.width, STAGE.depth), new THREE.ShadowMaterial({ opacity: .5 }));
  shadow.rotation.x = -Math.PI / 2;
  shadow.position.set(0, STAGE.top + .002, STAGE.z);
  shadow.receiveShadow = true;
  scene.add(shadow);

  const steel = new THREE.MeshPhongMaterial({ color: 0x1b1b1d, shininess: 60, specular: 0x555555 });
  const felt = new THREE.MeshPhongMaterial({ color: 0x2a2a2d, shininess: 8, specular: 0x0c0c0c });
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
      const model = new THREE.Group().add(group);
      holder.add(model);
      const points = necklace(group);
      if (points) {
        const { geometry, bottom } = bust(points);
        const block = new THREE.Mesh(geometry, felt);
        block.castShadow = block.receiveShadow = true;
        model.add(block);
        model.userData.bottom = bottom;
      }
      scene.add(holder);
      return { group, holder, size: box.getSize(new THREE.Vector3()) };
    },
    removeGarment({ group, holder }: Garment) {
      for (const mesh of group.children as THREE.Mesh<THREE.BufferGeometry, THREE.Material>[]) {
        mesh.geometry.dispose();
        mesh.material.dispose();
      }
      holder.children[1]?.traverse((o) => { if (o instanceof THREE.Mesh) o.geometry.dispose(); });
      holder.children[0].traverse((o) => { if (o instanceof THREE.Mesh && o.material === felt) o.geometry.dispose(); });
      scene.remove(holder);
      refresh();
    },
    /** Puts a garment on its stand at place `index` of `count`, scaled to fill that place. */
    place({ holder, size }: Garment, index: number, count: number, back: boolean) {
      const slot = Math.min(1.7, (STAGE.width - .3) / count);
      const scale = Math.min(slot * .92 / size.x, 1.5 / size.y, 1.2 / size.z);
      const [model, stand] = holder.children;
      const height = 1.2;
      model.scale.setScalar(scale);
      model.position.y = height;
      model.rotation.y = back ? Math.PI : 0;
      holder.position.set((index - (count - 1) / 2) * slot, 0, STAGE.z);
      const loop = model.userData.bottom as number | undefined;
      // above the crotch of trousers, below any neckline
      const top = height + (loop === undefined ? size.y * .3 : loop) * scale;
      if (stand) {
        const pole = stand.children[0];
        pole.scale.y = top - STAGE.top;
        pole.position.y = (top + STAGE.top) / 2;
      } else {
        const pole = new THREE.Mesh(new THREE.CylinderGeometry(.014, .014, 1), steel);
        pole.scale.y = top - STAGE.top;
        pole.position.y = (top + STAGE.top) / 2;
        const foot = new THREE.Mesh(new THREE.CylinderGeometry(.17, .18, .02, 48), steel);
        foot.position.y = STAGE.top + .01;
        pole.castShadow = foot.castShadow = true;
        holder.add(new THREE.Group().add(pole, foot));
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
