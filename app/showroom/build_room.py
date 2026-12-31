"""Builds the clothing showrooms in Blender and bakes their light for the app.

  blender --background --factory-startup --python app/showroom/build_room.py -- store

Rooms: store, agency, locker, boutique, street. Writes <name>.blend (editable),
src/assets/<name>.glb and src/assets/<name>.jpg; the store is called "showroom", the others "showroom-<room>".
Environment: SAMPLES, SIZE and OUT (asset folder) for quick drafts.
The back wall is at y = 2.2, the open side (camera) towards -y; one unit is one metre.
All rooms share the stage and the logo panel, the app places clothing and logo there.
"""
import math
import os
import sys

import bpy
from mathutils import Vector

HERE = os.path.dirname(os.path.abspath(__file__))
ROOM = sys.argv[sys.argv.index("--") + 1] if "--" in sys.argv else "store"
NAME = "showroom" if ROOM == "store" else "showroom-" + ROOM
ASSETS = os.environ.get("OUT") or os.path.join(HERE, "..", "src", "assets")
os.makedirs(ASSETS, exist_ok=True)
SIZE = int(os.environ.get("SIZE", 4096))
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


def marble(name, color, vein):
    """Thin bright veins where a distorted noise crosses its middle value."""
    mat = material(name, color, .01, stretch=(.7, .7, .7))
    nodes = mat.node_tree.nodes
    next(n for n in nodes if n.type == "TEX_NOISE").inputs["Distortion"].default_value = .7
    ramp = next(n for n in nodes if n.type == "VALTORGB").color_ramp
    ramp.elements[0].position, ramp.elements[1].position = .488, .512
    ramp.elements[0].color = ramp.elements[1].color = (*color, 1)
    ramp.elements.new(.5).color = (*vein, 1)
    return mat


def bricks(name, color, mortar, size=(.24, .075)):
    """Bricks (or tiles) on every upright wall: runs along x + y, rows along z."""
    mat = material(name, color)
    nodes, links = mat.node_tree.nodes, mat.node_tree.links
    coords, split, add = nodes.new("ShaderNodeTexCoord"), nodes.new("ShaderNodeSeparateXYZ"), nodes.new("ShaderNodeMath")
    join, tex = nodes.new("ShaderNodeCombineXYZ"), nodes.new("ShaderNodeTexBrick")
    links.new(coords.outputs["Object"], split.inputs[0])
    links.new(split.outputs[0], add.inputs[0])
    links.new(split.outputs[1], add.inputs[1])
    links.new(add.outputs[0], join.inputs[0])
    links.new(split.outputs[2], join.inputs[1])
    links.new(join.outputs[0], tex.inputs["Vector"])
    for key, value in {"Scale": 1, "Brick Width": size[0], "Row Height": size[1], "Mortar Size": .005, "Mortar Smooth": .2}.items():
        tex.inputs[key].default_value = value
    tex.inputs["Color1"].default_value = (*[c * .72 for c in color], 1)
    tex.inputs["Color2"].default_value = (*[c * 1.28 for c in color], 1)
    tex.inputs["Mortar"].default_value = (*mortar, 1)
    links.new(tex.outputs[0], next(n for n in nodes if n.type == "BSDF_PRINCIPLED").inputs["Base Color"])
    return mat


black = material("black", (.012, .012, .013))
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
    obj.rotation_euler = Vector(delta).to_track_quat("-Z", "Y").to_euler()


def rod(mat, a, b, radius, sides=16):
    """Round bar from point a to point b."""
    a, b = Vector(a), Vector(b)
    bpy.ops.mesh.primitive_cylinder_add(radius=radius, depth=(b - a).length, vertices=sides, location=(a + b) / 2,
                                        rotation=(b - a).to_track_quat("Z", "Y").to_euler())
    bpy.context.object.data.materials.append(mat)
    parts.append(bpy.context.object)


def shell(floor, wall, ceiling):
    """Only the sides that face the room."""
    box(floor, -W, W, FRONT, BACK, -.1, 0, drop=("back", "front", "bottom", "left", "right"))
    box(ceiling, -W, W, FRONT, BACK, H, H + .1, drop=("back", "front", "top", "left", "right"))
    box(wall, -W, W, BACK, BACK + .1, 0, H, drop=("back", "bottom", "top", "left", "right"))
    box(wall, -W - .1, -W, FRONT, BACK, 0, H, drop=("back", "front", "bottom", "top", "left"))
    box(wall, W, W + .1, FRONT, BACK, 0, H, drop=("back", "front", "bottom", "top", "right"))


PX, PY = 2.3, BACK - .16


def logo_panel(panel, led):
    """Stands off the wall with light behind its edges."""
    box(panel, -PX, PX, PY, PY + .05, 0, H, bevel=.008, drop=("back", "bottom", "top"))
    for side in (-1, 1):
        x = side * (PX - .02)
        box(led, x - .012, x + .012, PY + .08, PY + .1, 0, H, drop=("bottom", "top"))


def podium(stage, led):
    """Two floating steps with light underneath."""
    box(stage, -3.0, 3.0, -.65, 1.15, .1, .22, bevel=.012)
    box(black, -2.87, 2.87, -.52, 1.02, 0, .1, drop=("bottom", "top"))
    for y0 in (-.55, 1.03):
        box(led, -2.89, 2.89, y0, y0 + .02, .07, .085)
    for x0 in (-2.92, 2.9):
        box(led, x0, x0 + .02, -.53, 1.03, .07, .085)


def stage_spots(energy, logo, color=(1, .93, .85)):
    box(black, -3.1, 3.1, -1.92, -1.88, H - .1, H - .06)
    for i in range(5):
        x = (i - 2) * 1.3
        bpy.ops.mesh.primitive_cylinder_add(radius=.045, depth=.2, location=(x, -1.9, H - .22), rotation=(math.radians(-28), 0, 0))
        bpy.context.object.data.materials.append(black)
        parts.append(bpy.context.object)
        light("SPOT", f"stage {i}", (x, -1.8, H - .35), (x, .2, .4), energy, color)
    light("SPOT", "logo", (0, -1.2, H - .15), (0, BACK, 2.6), logo, color, angle=70)


def store():
    """Concrete, timber slats and warm light."""
    wood = material("wood", (.25, .125, .058), .4, stretch=(9, 9, .7))
    led = material("led", (1, .7, .4), emission=16)
    lamp = material("lamp", (1, .93, .84), emission=14)
    shell(material("floor", (.12, .115, .11), .3), material("plaster", (.17, .165, .165), .16), material("ceiling", (.05, .05, .052)))
    logo_panel(material("panel", (.085, .086, .094), .2), led)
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
    for side in (-1, 1):  # light line where the slats end
        a, b = sorted((side * W, side * (W - .02)))
        box(led, a, b, BACK - 2.2, BACK - 2.18, 0, H, drop=("bottom", "top"))
    podium(material("stage", (.2, .19, .185), .16), led)
    for y0 in (-1.0, 1.3):
        box(lamp, -3.3, 3.3, y0, y0 + .05, H - .035, H - .005, drop=("top",))
    for x0 in (-3.35, 3.3):
        box(lamp, x0, x0 + .05, -1.0, 1.35, H - .035, H - .005, drop=("top",))
    stage_spots(200, 420)
    for side in (-1, 1):
        light("SPOT", f"slats {side}", (side * 3.55, 1.25, H - .1), (side * 3.55, BACK, .6), 130, (1, .8, .58), angle=80)
    light("AREA", "front", (0, -4.6, 3.3), (0, 1, .8), 60, (.86, .92, 1), size=(6, 1.6))


def flag(cloth, trim, brass, x, y, side):
    """Flag on a floor stand: fixed along the pole, the free end drops down in folds."""
    rod(brass, (x, y, 0), (x, y, .05), .17, 32)
    rod(brass, (x, y, .05), (x, y, 2.72), .016)
    bpy.ops.mesh.primitive_uv_sphere_add(radius=.045, location=(x, y, 2.75), segments=20, ring_count=12)
    bpy.context.object.data.materials.append(brass)
    parts.append(bpy.context.object)
    cols, rows = 72, 26
    points, faces, mats = [], [], []
    for r in range(rows + 1):
        t = r / rows
        for c in range(cols + 1):
            u = c / cols
            width = .16 + .24 * t ** .7
            fold = math.cos(u * 19 + .8 * t) * (.022 + .03 * t) * min(1, u * 6)
            top, bottom = 2.64 - .5 * u ** 1.3, 1.12 - .3 * u
            points.append((x + side * u * width, y - .02 - .05 * u + fold, top + (bottom - top) * t))
    for r in range(rows):
        for c in range(cols):
            a = r * (cols + 1) + c
            faces.append((a, a + cols + 1, a + cols + 2, a + 1)[::side])
            mats.append(1 if r in (0, rows - 1) or c == cols - 1 else 0)
    mesh = bpy.data.meshes.new("flag")
    mesh.from_pydata(points, [], faces)
    mesh.materials.append(cloth)
    mesh.materials.append(trim)
    mesh.polygons.foreach_set("material_index", mats)
    mesh.polygons.foreach_set("use_smooth", [True] * len(faces))
    obj = bpy.data.objects.new("flag", mesh)
    scene.collection.objects.link(obj)
    parts.append(obj)


def agency():
    """Government lobby: dark marble, walnut, brass and flags."""
    brass = material("brass", (.62, .38, .13), .12)
    walnut = material("walnut", (.115, .052, .026), .45, stretch=(7, 7, .5))
    led = material("led", (1, .78, .5), emission=13)
    lamp = material("lamp", (1, .92, .8), emission=12)
    shell(marble("floor", (.045, .046, .05), (.13, .12, .105)), material("wall", (.05, .05, .055), .15), material("ceiling", (.06, .058, .056)))
    logo_panel(marble("panel", (.028, .032, .036), (.12, .1, .07)), led)
    for side in (-1, 1):
        x = side * (PX - .1)
        box(brass, x - .012, x + .012, PY - .012, PY, 0, H, drop=("back", "bottom", "top"))
        for n in range(3):  # walnut panels with brass joints
            a = PX + .16 + n * .74
            lo, hi = sorted((side * a, side * (a + .7)))
            for z0, z1 in ((.18, 1.3), (1.34, 2.6), (2.64, H)):
                box(walnut, lo, hi, BACK - .07, BACK, z0, z1, bevel=.006, drop=("back",))
            joint = side * (a + .72)
            box(brass, joint - .008, joint + .008, BACK - .05, BACK, 0, H, drop=("back", "bottom", "top"))
        lo, hi = sorted((side * (PX + .1), side * W))
        box(black, lo, hi, BACK - .09, BACK, 0, .16, drop=("back", "bottom"))
        # fluted pillar on the side wall
        for n in range(9):
            rod(walnut, (side * (W - .06), BACK - .7 - n * .1, 0), (side * (W - .06), BACK - .7 - n * .1, H), .05)
    for x in (-3.7, 3.7):  # brass inlay in the floor
        box(brass, x - .015, x + .015, FRONT, BACK - .1, 0, .002, drop=("bottom", "back", "front"))
    navy, wine = material("navy", (.018, .035, .12), .1), material("wine", (.2, .014, .02), .1)
    for side, cloth in ((-1, navy), (1, wine)):
        flag(cloth, brass, brass, side * 3.4, 1.55, side)
    podium(marble("stage", (.05, .052, .056), (.13, .12, .1)), led)
    box(brass, -3.004, 3.004, -.654, 1.154, .15, .162, drop=("top", "bottom"))
    for y0 in (-1.0, 1.35):
        box(lamp, -3.6, 3.6, y0, y0 + .07, H - .035, H - .005, drop=("top",))
    stage_spots(230, 520)
    for side in (-1, 1):
        light("SPOT", f"wall {side}", (side * 3.45, .7, H - .1), (side * 3.45, BACK, 1.5), 330, (1, .85, .65), angle=75)
    light("AREA", "front", (0, -4.6, 3.3), (0, 1, .8), 90, (1, .95, .88), size=(6, 1.6))


def locker():
    """Changing room: steel lockers, tiles, benches and cool tubes."""
    steel = material("steel", (.075, .115, .16), .1)
    dark = material("dark steel", (.03, .042, .056))
    chrome = material("chrome", (.5, .52, .54))
    seat = material("seat", (.32, .185, .09), .35, stretch=(.8, 9, 9))
    led = material("led", (.75, .88, 1), emission=12)
    tube = material("tube", (.86, .94, 1), emission=16)
    shell(material("floor", (.15, .16, .165), .22), bricks("tiles", (.4, .43, .44), (.2, .21, .22), (.3, .15)), material("ceiling", (.12, .125, .13)))
    logo_panel(material("panel", (.06, .075, .095), .18), led)
    face = BACK - .5
    for side in (-1, 1):
        for n in range(5):
            a = PX + .12 + n * .43
            lo, hi = sorted((side * a, side * (a + .42)))
            box(dark, lo, hi, face + .012, BACK, 0, 2.2, drop=("back", "bottom"))
            for z0, z1 in ((.1, 1.62), (1.65, 2.17)):
                box(steel, lo + .012, hi - .012, face - .008, face + .012, z0, z1, bevel=.005, drop=("back",))
                for s in range(4 if z1 > 2 else 6):  # vents
                    z = z1 - .1 - s * .035
                    box(black, lo + .12, hi - .12, face - .0095, face - .0075, z, z + .012, drop=("back",))
            handle = hi - .07
            box(chrome, handle - .012, handle + .012, face - .04, face - .008, .84, 1.0, bevel=.004)
            box(chrome, handle - .012, handle + .012, face - .03, face - .008, 1.86, 1.93, bevel=.004)
            box(chrome, (lo + hi) / 2 - .045, (lo + hi) / 2 + .045, face - .011, face - .008, 1.31, 1.35, drop=("back",))
        lo, hi = sorted((side * 3.15, side * 4.5))
        for n in range(3):  # bench
            box(seat, lo, hi, 1.18 + n * .115, 1.28 + n * .115, .43, .465, bevel=.006)
        for x in (lo + .15, hi - .15):
            box(chrome, x - .02, x + .02, 1.2, 1.24, 0, .43, drop=("bottom", "top"))
            box(chrome, x - .02, x + .02, 1.44, 1.48, 0, .43, drop=("bottom", "top"))
        rod(chrome, (side * (PX + .1), BACK - .12, 3.05), (side * W, BACK - .12, 3.05), .035)  # pipes
        rod(dark, (side * (PX + .1), BACK - .12, 3.2), (side * W, BACK - .12, 3.2), .055)
    podium(material("stage", (.13, .14, .15), .2), led)
    for x in (-3.4, -1.15, 1.15, 3.4):
        rod(tube, (x, -1.6, H - .08), (x, 1.5, H - .08), .022)
        box(chrome, x - .08, x + .08, -1.7, 1.6, H - .05, H - .02, drop=("top",))
    stage_spots(150, 360, (.9, .95, 1))
    for side in (-1, 1):
        light("SPOT", f"lockers {side}", (side * 3.4, -.8, H - .1), (side * 3.4, BACK, 1.1), 230, (.88, .94, 1), angle=65)
    light("AREA", "front", (0, -4.6, 3.3), (0, 1, .8), 90, (.86, .93, 1), size=(6, 1.6))


def boutique():
    """Bright shop: plaster niches, oak, brass and folded clothes."""
    oak = material("oak", (.5, .31, .165), .28, stretch=(.7, 9, 9))
    plaster = material("plaster", (.66, .59, .5), .05)
    brass = material("brass", (.7, .45, .18), .08)
    led = material("led", (1, .8, .55), emission=9)
    lamp = material("lamp", (1, .94, .86), emission=10)
    shell(material("floor", (.5, .335, .2), .3, stretch=(6, .5, 1)), plaster, material("ceiling", (.72, .68, .62)))
    logo_panel(material("panel", (.24, .085, .05), .1), led)
    cloth = [material(f"cloth {i}", c, .06) for i, c in enumerate((
        (.62, .55, .45), (.2, .06, .04), (.06, .075, .09), (.42, .3, .18), (.15, .18, .12), (.75, .71, .64)))]
    number = 0
    for side in (-1, 1):
        lo, hi = sorted((side * (PX + .24), side * (W - .22)))
        for x0, x1 in ((lo - .08, lo), (hi, hi + .08)):  # frame of the shelf
            box(plaster, x0, x1, BACK - .42, BACK, 0, 3.1, bevel=.01, drop=("back", "bottom"))
        box(plaster, lo - .08, hi + .08, BACK - .42, BACK, 3.1, 3.5, bevel=.01, drop=("back",))
        for z in (.3, 1.75, 2.25, 2.75):
            box(oak, lo, hi, BACK - .4, BACK, z, z + .035, bevel=.004, drop=("back", "left", "right"))
            box(led, lo + .03, hi - .03, BACK - .03, BACK - .015, z - .02, z - .006, drop=("back",))
        for shelf in (.335, 1.785, 2.285):  # folded stacks
            for n in range(4):
                x = lo + .26 + n * (hi - lo - .52) / 3
                if (n + round(shelf * 10)) % 4 == 3:
                    rod(brass if shelf > 2 else cloth[0], (x, BACK - .21, shelf), (x, BACK - .21, shelf + .24), .07, 32)
                    continue
                for k in range(3 + (n + number) % 3):
                    d = .008 * ((k * 7 + n) % 3 - 1)
                    box(cloth[(number + k // 2) % 6], x - .15 + d, x + .15 + d, BACK - .34, BACK - .08, shelf + k * .042, shelf + .04 + k * .042, bevel=.015)
                number += 1
        rod(brass, (lo, BACK - .22, 1.62), (hi, BACK - .22, 1.62), .013)  # rail with hanging clothes
        x = lo + .2
        while x < hi - .15:
            drop = .72 + .16 * ((number * 5) % 4) / 3
            box(cloth[number % 6], x, x + .05, BACK - .4, BACK - .05, 1.52 - drop, 1.52, bevel=.022)
            rod(brass, (x + .025, BACK - .22, 1.5), (x + .025, BACK - .22, 1.62), .005, 8)
            number += 1
            x += .085 if number % 5 else .3
    podium(material("stage", (.6, .52, .42), .06), led)
    for y0 in (-1.0, 1.3):
        box(lamp, -3.3, 3.3, y0, y0 + .05, H - .035, H - .005, drop=("top",))
    stage_spots(150, 260)
    light("AREA", "front", (0, -4.6, 3.3), (0, 1, .8), 110, (1, .96, .9), size=(6, 1.6))


def street():
    """Back street at night: brick, shutter and neon."""
    brick = bricks("brick", (.16, .062, .042), (.05, .047, .045))
    metal = material("metal", (.07, .075, .08), .25)
    rust = material("rust", (.13, .06, .03), .5)
    concrete = material("concrete", (.13, .13, .135), .3)
    pink, cyan = material("pink", (1, .06, .4), emission=22), material("cyan", (.04, .62, 1), emission=22)
    window = material("window", (1, .42, .12), emission=.42)
    shell(material("floor", (.032, .034, .038), .45), brick, material("sky", (.004, .005, .009)))
    box(metal, -PX, PX, PY + .02, PY + .05, 0, H, drop=("back", "bottom", "top"))
    z = .06
    while z < H - .05:  # shutter
        box(metal, -PX + .06, PX - .06, PY, PY + .03, z, z + .075, bevel=.012, drop=("back",))
        z += .09
    for side, neon in ((-1, pink), (1, cyan)):
        x = side * (PX + .05)
        box(metal, x - .06, x + .06, PY - .03, BACK, 0, H, drop=("back", "bottom", "top"))
        rod(neon, (x, PY - .06, .5), (x, PY - .06, 3.45), .016)
        a, b = side * (PX + .42), side * (PX + 1.32)  # lit window with bars
        lo, hi = sorted((a, b))
        box(concrete, lo - .07, hi + .07, BACK - .07, BACK, 1.93, 2.0, drop=("back",))
        box(concrete, lo - .05, hi + .05, BACK - .04, BACK, 3.1, 3.2, drop=("back",))
        box(window, lo, hi, BACK - .012, BACK, 2.0, 3.1, drop=("back",))
        for n in range(4):
            bar = lo + n * (hi - lo) / 3
            box(black, bar - .014, bar + .014, BACK - .035, BACK - .012, 2.0, 3.1, drop=("back",))
        box(black, lo, hi, BACK - .035, BACK - .012, 2.52, 2.55, drop=("back",))
        rod(rust, (side * 4.2, BACK - .08, 0), (side * 4.2, BACK - .08, H), .05)  # drain pipe
        for z in (.7, 2.1, 3.4):
            rod(metal, (side * 4.2, BACK - .08, z), (side * 4.2, BACK - .08, z + .06), .064)
    # left: crates, right: barrels
    crate = material("crate", (.21, .125, .062), .4, stretch=(.8, .8, 8))
    for x, y, z, w in ((-3.85, 1.6, 0, .6), (-3.25, 1.72, 0, .5), (-3.8, 1.62, .6, .46)):
        box(crate, x - w / 2 + .02, x + w / 2 - .02, y - w / 2 + .02, y + w / 2 - .02, z, z + w, drop=("bottom",))
        for h in (0, w - .07):
            box(crate, x - w / 2, x + w / 2, y - w / 2, y + w / 2, z + h, z + h + .07, bevel=.004)
        for c in (-1, 1):
            box(crate, x + c * (w / 2 - .035) - .035, x + c * (w / 2 - .035) + .035, y - w / 2, y - w / 2 + .03, z + .07, z + w - .07)
    for x, y in ((3.3, 1.7), (3.88, 1.6)):
        rod(rust if x > 3.5 else metal, (x, y, 0), (x, y, .86), .27, 40)
        for z in (.02, .29, .57, .84):
            rod(metal, (x, y, z - .012), (x, y, z + .012), .282, 40)
    podium(concrete, pink)
    stage_spots(130, 230, (.92, .94, 1))
    light("AREA", "pink", (-4.2, -1.5, 2.4), (-1, 1.5, .8), 32, (1, .12, .5), size=(.4, 2))
    light("AREA", "cyan", (4.2, -1.5, 2.4), (1, 1.5, .8), 48, (.08, .6, 1), size=(.4, 2))
    light("AREA", "front", (0, -4.6, 3.3), (0, 1, .8), 22, (.7, .8, 1), size=(6, 1.6))


AMBIENT = {"boutique": (.09, .085, .08), "locker": (.03, .034, .04), "street": (.008, .01, .02)}
{"store": store, "agency": agency, "locker": locker, "boutique": boutique, "street": street}[ROOM]()


world = bpy.data.worlds.new("world")
scene.world = world
world.use_nodes = True
next(n for n in world.node_tree.nodes if n.type == "BACKGROUND").inputs[0].default_value = (*AMBIENT.get(ROOM, (.02, .021, .024)), 1)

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
image.save_render(os.path.join(ASSETS, NAME + ".jpg"), scene=scene)
scene.render.image_settings.file_format = "PNG"

for slot in room.material_slots:  # the .blend stays editable without the 200 MB bake
    nodes = slot.material.node_tree.nodes
    nodes.remove(next(n for n in nodes if n.type == "TEX_IMAGE"))
bpy.data.images.remove(image)
bpy.ops.wm.save_as_mainfile(filepath=os.path.join(os.environ.get("OUT") or HERE, NAME + ".blend"), compress=True)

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
bpy.ops.export_scene.gltf(filepath=os.path.join(ASSETS, NAME + ".glb"), export_format="GLB",
                          export_materials="NONE", export_normals=False, export_lights=False, export_cameras=False)
print("DONE")
