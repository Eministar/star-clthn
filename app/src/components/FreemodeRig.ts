import * as THREE from "three";

export type Joint = {parent: number; tag: number; translation: number[]; rotation: number[]; scale: number[]};
export type Pose = "bind" | "t" | "stand" | "walk" | "sprint" | "sit";

// Bind and animate in the YDD coordinate system. The viewer applies Z-up conversion
// and framing only after skinning, so the skeleton stays detached from its scene.
export function makeRig(joints: Joint[]) {
  const bones = joints.map(j => {
    const b = new THREE.Bone();
    b.position.fromArray(j.translation);
    b.quaternion.fromArray(j.rotation).normalize();
    b.scale.fromArray(j.scale);
    return b;
  });
  const roots: THREE.Bone[] = [];
  joints.forEach(({parent},i) => {
    if (parent < 0) roots.push(bones[i]);
    else bones[parent].add(bones[i]);
  });
  const update = () => roots.forEach(b => b.updateMatrixWorld(true));
  update();
  const skeleton = new THREE.Skeleton(bones);
  const rest = bones.map(b => b.quaternion.clone());
  const byTag = new Map(joints.map((j,i) => [j.tag, bones[i]]));
  const axes = new Map<THREE.Bone,THREE.Vector3>();
  const points = new Float32Array(bones.length*6);
  const geometry = new THREE.BufferGeometry();
  geometry.setAttribute("position",new THREE.BufferAttribute(points,3));
  const lines = new THREE.LineSegments(geometry,new THREE.LineBasicMaterial({
    color:0x52efff,depthTest:false,depthWrite:false,transparent:true,
  }));
  lines.rotation.x = -Math.PI / 2;
  lines.renderOrder = 9999;
  lines.frustumCulled = false;
  const direction = new THREE.Vector3(), local = new THREE.Quaternion();
  function aim(from: number, to: number, x:number, y:number, z:number) {
    const b=byTag.get(from), end=byTag.get(to);
    if (!b || !end || !b.parent || b!==end.parent) return;
    if (!axes.has(b)) axes.set(b, end.position.clone().normalize());
    b.parent.updateWorldMatrix(true,false);
    b.parent.getWorldQuaternion(local).invert();
    direction.set(x,-y,z).normalize().applyQuaternion(local);
    const current = axes.get(b)!.clone().applyQuaternion(b.quaternion);
    b.quaternion.premultiply(local.setFromUnitVectors(current,direction));
  }

  function pose(name: Pose, frame:number) {
    bones.forEach((b,i) => b.quaternion.copy(rest[i]));
    const running=name==="sprint", moving=running||name==="walk", sitting=name==="sit";
    const cycle = frame/60*Math.PI*2;
    if (name!=="bind") {
      for (const sign of [-1,1]) {
        const left=sign===1, wave=sign*Math.cos(cycle);
        const swing=moving ? wave*(running ? .85 : .43) : 0;
        const bend=moving ? Math.max(0,sign*Math.sin(cycle))*(running ? 1.65 : .7) : 0;
        const thigh = sitting ? Math.PI/2 : swing;
        const calf = sitting ? 0 : swing-bend;
        aim(left?58271:51826,left?63931:36864,0,Math.sin(thigh),-Math.cos(thigh));
        aim(left?63931:36864,left?14201:52301,0,Math.sin(calf),-Math.cos(calf));
        aim(left?14201:52301,left?2108:20781,sign*.04,1,-.33);
        const arm=running ? -swing-.45 : -swing;
        const forearm=sitting ? Math.PI/2 : arm+(running?1.45:.16);
        const t=name==="t";
        aim(left?45509:40269,left?61163:28252,sign*(t?1:.2),t?0:Math.sin(arm),t?0:-Math.cos(arm));
        aim(left?61163:28252,left?18905:57005,sign*(t?1:.07),t?0:Math.sin(forearm),t?0:-Math.cos(forearm));
      }
    }
    update();
    joints.forEach(({parent},i) => {
      points.set(bones[parent<0?i:parent].matrixWorld.elements.slice(12,15),i*6);
      points.set(bones[i].matrixWorld.elements.slice(12,15),i*6+3);
    });
    geometry.attributes.position.needsUpdate=true;
    skeleton.update();
  }
  pose("bind",0);
  return {skeleton,lines,pose,dispose:()=>{geometry.dispose();lines.material.dispose();skeleton.dispose();}};
}
