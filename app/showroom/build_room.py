"""Builds the clothing showroom in Blender and bakes its light for the app.

  blender --background --factory-startup --python app/showroom/build_room.py

Writes showroom.blend (editable), src/assets/showroom.glb and src/assets/showroom.jpg.
The back wall is at y = 2.2, the open side (camera) towards -y; one unit is one metre.
"""
import math
import os

import bpy

HERE = os.path.dirname(os.path.abspath(__file__))
ASSETS = os.path.join(HERE, "..", "src", "assets")
os.makedirs(ASSETS, exist_ok=True)
SIZE = 4096
W, BACK, FRONT, H = 4.6, 2.2, -7.0, 3.9

bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene


def material(name, color, noise=0.0, emission=0.0, stretch=(1, 1, 1)):
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    nodes, links = mat.node_tree.nodes, mat.node_tree.links
    bsdf = next(n for n in nodes if n.type == "BSDF_PRINCIPLED")
    bsdf.inputs["Base Color"].default_value = (*color, 1)
    bsdf.inputs["Roughness"].default_value = 1
    bsdf.inputs["Specular IOR Level"].default_value = 0  # reflections cannot be baked, they follow the eye
    if emission:
        bsdf.inputs["Emission Color"].default_value = (*color, 1)
        bsdf.inputs["Emission Strength"].default_value = emission
    if noise:
        coords, mapping = nodes.new("ShaderNodeTexCoord"), nodes.new("ShaderNodeMapping")
        mapping.inputs["Scale"].default_value = stretch
        tex, ramp = nodes.new("ShaderNodeTexNoise"), nodes.new("ShaderNodeValToRGB")
        tex.inputs["Scale"].default_value = 1.6
        tex.inputs["Detail"].default_value = 9
        tex.inputs["Roughness"].default_value = .62
        ramp.color_ramp.elements[0].position, ramp.color_ramp.elements[1].position = .3, .7
        ramp.color_ramp.elements[0].color = (*[c * (1 - noise) for c in color], 1)
        ramp.color_ramp.elements[1].color = (*[c * (1 + noise) for c in color], 1)
        links.new(coords.outputs["Object"], mapping.inputs["Vector"])
        links.new(mapping.outputs["Vector"], tex.inputs["Vector"])
        links.new(tex.outputs[0], ramp.inputs[0])
        links.new(ramp.outputs[0], bsdf.inputs["Base Color"])
    return mat


floor = material("floor", (.12, .115, .11), .3)
plaster = material("plaster", (.17, .165, .165), .16)
panel = material("panel", (.085, .086, .094), .2)
wood = material("wood", (.25, .125, .058), .4, stretch=(9, 9, .7))
stage = material("stage", (.2, .19, .185), .16)
ceiling = material("ceiling", (.05, .05, .052))
black = material("black", (.012, .012, .013))
led = material("led", (1, .7, .4), emission=16)
lamp = material("lamp", (1, .93, .84), emission=14)
parts = []


def box(mat, x0, x1, y0, y1, z0, z1, bevel=0.0, drop=()):
    """Axis-aligned box; `drop` removes unseen sides ("back", "bottom", ...) to save lightmap space."""
    bpy.ops.mesh.primitive_cube_add(size=1, location=((x0 + x1) / 2, (y0 + y1) / 2, (z0 + z1) / 2))
    obj = bpy.context.object
    obj.scale = (x1 - x0, y1 - y0, z1 - z0)
    bpy.ops.object.transform_apply(location=True, rotation=True, scale=True)
    normals = {"back": (0, 1, 0), "front": (0, -1, 0), "bottom": (0, 0, -1), "top": (0, 0, 1), "left": (-1, 0, 0), "right": (1, 0, 0)}
    import bmesh
    bm = bmesh.new()
    bm.from_mesh(obj.data)
    gone = [f for f in bm.faces if any(f.normal.dot(normals[d]) > .9 for d in drop)]
    bmesh.ops.delete(bm, geom=gone, context="FACES")
    bm.to_mesh(obj.data)
    bm.free()
    if bevel:
        mod = obj.modifiers.new("bevel", "BEVEL")
        mod.width, mod.segments = bevel, 3
        bpy.ops.object.modifier_apply(modifier="bevel")
    obj.data.materials.append(mat)
    parts.append(obj)


# Shell: only the sides that face the room.
box(floor, -W, W, FRONT, BACK, -.1, 0, drop=("back", "front", "bottom", "left", "right"))
box(ceiling, -W, W, FRONT, BACK, H, H + .1, drop=("back", "front", "top", "left", "right"))
box(plaster, -W, W, BACK, BACK + .1, 0, H, drop=("back", "bottom", "top", "left", "right"))
box(plaster, -W - .1, -W, FRONT, BACK, 0, H, drop=("back", "front", "bottom", "top", "left"))
box(plaster, W, W + .1, FRONT, BACK, 0, H, drop=("back", "front", "bottom", "top", "right"))

# Logo panel, standing off the wall with warm light behind its edges.
PX, PY = 2.3, BACK - .16
box(panel, -PX, PX, PY, PY + .05, 0, H, bevel=.008, drop=("back", "bottom", "top"))
for side in (-1, 1):
    x = side * (PX - .02)
    box(led, x - .012, x + .012, PY + .08, PY + .1, 0, H, drop=("bottom", "top"))

# Timber slats left and right of the panel and along the side walls.
x = PX + .22
while x < W - .05:
    for side in (-1, 1):
        box(wood, side * x - .024, side * x + .024, BACK - .06, BACK, 0, H, drop=("back", "bottom", "top"))
    x += .095
y = BACK - .14
while y > BACK - 2.1:
    for side, hidden in ((-1, "left"), (1, "right")):
        a, b = sorted((side * W, side * (W - .06)))
        box(wood, a, b, y - .024, y + .024, 0, H, drop=(hidden, "bottom", "top"))
    y -= .095

# Light line on both side walls where the slats end.
for side in (-1, 1):
    a, b = sorted((side * W, side * (W - .02)))
    box(led, a, b, BACK - 2.2, BACK - 2.18, 0, H, drop=("bottom", "top"))

# Stage: two floating steps with light underneath.
box(stage, -3.0, 3.0, -.65, 1.15, .1, .22, bevel=.012)
box(black, -2.87, 2.87, -.52, 1.02, 0, .1, drop=("bottom", "top"))
for y0 in (-.55, 1.03):
    box(led, -2.89, 2.89, y0, y0 + .02, .07, .085)
for x0 in (-2.92, 2.9):
    box(led, x0, x0 + .02, -.53, 1.03, .07, .085)

# Ceiling: light frame above the stage and a track with spots.
for y0 in (-1.0, 1.3):
    box(lamp, -3.3, 3.3, y0, y0 + .05, H - .035, H - .005, drop=("top",))
for x0 in (-3.35, 3.3):
    box(lamp, x0, x0 + .05, -1.0, 1.35, H - .035, H - .005, drop=("top",))
box(black, -3.1, 3.1, -1.92, -1.88, H - .1, H - .06)


def light(kind, name, loc, target, energy, color=(1, .93, .85), size=.3, angle=40):
    data = bpy.data.lights.new(name, kind)
    data.energy, data.color = energy, color
    if kind == "SPOT":
        data.spot_size, data.spot_blend, data.shadow_soft_size = math.radians(angle), .7, .08
    else:
        data.shape, data.size, data.size_y = "RECTANGLE", *size
    obj = bpy.data.objects.new(name, data)
    scene.collection.objects.link(obj)
    obj.location = loc
    delta = [b - a for a, b in zip(loc, target)]
    from mathutils import Vector
    obj.rotation_euler = Vector(delta).to_track_quat("-Z", "Y").to_euler()


for i in range(5):
    x = (i - 2) * 1.3
    bpy.ops.mesh.primitive_cylinder_add(radius=.045, depth=.2, location=(x, -1.9, H - .22), rotation=(math.radians(-28), 0, 0))
    bpy.context.object.data.materials.append(black)
    parts.append(bpy.context.object)
    light("SPOT", f"stage {i}", (x, -1.8, H - .35), (x, .2, .4), 200)
light("SPOT", "logo", (0, -1.2, H - .15), (0, BACK, 2.6), 420, angle=70)
for side in (-1, 1):
    light("SPOT", f"slats {side}", (side * 3.55, 1.25, H - .1), (side * 3.55, BACK, .6), 130, (1, .8, .58), angle=80)
light("AREA", "front", (0, -4.6, 3.3), (0, 1, .8), 60, (.86, .92, 1), size=(6, 1.6))

world = bpy.data.worlds.new("world")
scene.world = world
world.use_nodes = True
next(n for n in world.node_tree.nodes if n.type == "BACKGROUND").inputs[0].default_value = (.02, .021, .024, 1)

cam = bpy.data.objects.new("camera", bpy.data.cameras.new("camera"))
scene.collection.objects.link(cam)
cam.location, cam.rotation_euler, cam.data.angle = (0, -6.4, 1.6), (math.radians(90), 0, 0), math.radians(54)
scene.camera = cam

# Join, unwrap into one atlas, bake all light into it.
bpy.ops.object.select_all(action="DESELECT")
for obj in parts:
    obj.select_set(True)
bpy.context.view_layer.objects.active = parts[0]
bpy.ops.object.join()
room = bpy.context.object
room.name = "room"
while room.data.uv_layers:
    room.data.uv_layers.remove(room.data.uv_layers[0])
room.data.uv_layers.new(name="light")
bpy.ops.object.mode_set(mode="EDIT")
bpy.ops.mesh.select_all(action="SELECT")
bpy.ops.uv.smart_project(angle_limit=math.radians(66), island_margin=.0012)
bpy.ops.object.mode_set(mode="OBJECT")

image = bpy.data.images.new("light", SIZE, SIZE, float_buffer=True)
for slot in room.material_slots:
    node = slot.material.node_tree.nodes.new("ShaderNodeTexImage")
    node.image = image
    slot.material.node_tree.nodes.active = node

scene.render.engine = "CYCLES"
prefs = bpy.context.preferences.addons["cycles"].preferences
for kind in ("OPTIX", "CUDA", "HIP", "ONEAPI"):
    try:
        prefs.compute_device_type = kind
        prefs.get_devices()
        if any(d.type == kind for d in prefs.devices):
            for d in prefs.devices:
                d.use = d.type == kind
            scene.cycles.device = "GPU"
            break
    except TypeError:
        continue
print("BAKE", scene.cycles.device)
scene.cycles.samples = int(os.environ.get("SAMPLES", 1500))
scene.cycles.max_bounces = 6
scene.render.bake.margin = 6
bpy.ops.object.bake(type="COMBINED")

scene.view_settings.view_transform = "AgX"
scene.view_settings.look = next(l for l in ("AgX - Medium High Contrast", "None") if l in
                                [i.identifier for i in scene.view_settings.bl_rna.properties["look"].enum_items] or l == "None")
scene.render.image_settings.file_format = "JPEG"
scene.render.image_settings.quality = 90
image.save_render(os.path.join(ASSETS, "showroom.jpg"), scene=scene)
scene.render.image_settings.file_format = "PNG"

for slot in room.material_slots:  # the .blend stays editable without the 200 MB bake
    nodes = slot.material.node_tree.nodes
    nodes.remove(next(n for n in nodes if n.type == "TEX_IMAGE"))
bpy.data.images.remove(image)
bpy.ops.wm.save_as_mainfile(filepath=os.path.join(HERE, "showroom.blend"), compress=True)

# The floor becomes its own mesh so the app can make it slightly see-through (mirror effect).
index = next(i for i, s in enumerate(room.material_slots) if s.material.name == "floor")
bpy.ops.object.mode_set(mode="EDIT")
bpy.ops.mesh.select_all(action="DESELECT")
room.active_material_index = index
bpy.ops.object.material_slot_select()
bpy.ops.mesh.separate(type="SELECTED")
bpy.ops.object.mode_set(mode="OBJECT")
assert len(room.data.polygons) > 100, "only the floor may be separated"
plain = {n: bpy.data.materials.new(n) for n in ("room-light", "floor-light")}
for obj in [o for o in scene.objects if o.type == "MESH"]:
    is_floor = obj is not room
    obj.name = "floor" if is_floor else "room"
    obj.data.materials.clear()
    obj.data.materials.append(plain["floor-light" if is_floor else "room-light"])
bpy.ops.export_scene.gltf(filepath=os.path.join(ASSETS, "showroom.glb"), export_format="GLB",
                          export_materials="NONE", export_normals=False, export_lights=False, export_cameras=False)
print("DONE")
