# SPDX-License-Identifier: GPL-3.0-or-later
"""StowLock's rendered interface materials, made with Blender's Python module.

    python -m venv venv && venv/bin/pip install bpy==5.3.0
    venv/bin/python assets/blender/render.py            # everything
    venv/bin/python assets/blender/render.py lock hero  # some of it

Everything is built from code here, so a colour or size change is one edit
and a re-run. The pictures go to assets/ui/, each at twice the size it's
shown (sharp on HiDPI screens). The hero and the lock are also saved as
.blend files in assets/blender/ to open and play with in Blender.

Colours are the interface's own (src/ui/theme.slint): keep the two in step.
"""

import math
import os
import sys

import bpy
import addon_utils

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
OUT = os.path.join(ROOT, "assets", "ui")
LOGO = os.path.join(ROOT, "assets", "stowlock.svg")
SAMPLES = int(os.environ.get("STOWLOCK_SAMPLES", "96"))

THEMES = {
    "dark": dict(
        bg="0C1016", card="131922", control="1A212C", hover="212A37",
        border="263040", accent="34D399", accent_dark="059669",
        warning="FBBF24", error="F87171", shadow=0.55,
    ),
    "light": dict(
        bg="F5F7FA", card="FFFFFF", control="F1F4F8", hover="E9EEF4",
        border="DCE3EB", accent="047857", accent_dark="065F46",
        warning="975A06", error="B91C1C", shadow=0.18,
    ),
}
EMERALD, EMERALD_DARK = "34D399", "059669"


def lin(hex_colour, a=1.0):
    """sRGB hex to Blender's linear colour."""
    def ch(v):
        v /= 255.0
        return v / 12.92 if v <= 0.04045 else ((v + 0.055) / 1.055) ** 2.4
    h = int(hex_colour, 16)
    return (ch(h >> 16 & 255), ch(h >> 8 & 255), ch(h & 255), a)


def scale(c, k):
    return (c[0] * k, c[1] * k, c[2] * k, c[3])


# ---------------------------------------------------------------- scene setup

def fresh(width, height, transparent=True):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    s = bpy.context.scene
    s.render.engine = "CYCLES"
    s.cycles.device = "CPU"
    s.cycles.samples = SAMPLES
    s.cycles.use_denoising = True
    s.render.resolution_x = width
    s.render.resolution_y = height
    s.render.resolution_percentage = 100
    s.render.film_transparent = transparent
    s.render.image_settings.file_format = "PNG"
    s.render.image_settings.color_mode = "RGBA"
    s.render.image_settings.compression = 100
    # Exact colours: no filmic curve.
    s.view_settings.view_transform = "Standard"
    s.view_settings.look = "None"
    world = bpy.data.worlds.new("world")
    world.use_nodes = True
    world.node_tree.nodes["Background"].inputs[0].default_value = (0.02, 0.02, 0.025, 1)
    world.node_tree.nodes["Background"].inputs[1].default_value = 0.6
    s.world = world
    return s


def top_camera(width_px, height_px):
    cam = bpy.data.cameras.new("cam")
    cam.type = "ORTHO"
    cam.ortho_scale = max(width_px, height_px) / 100.0
    obj = bpy.data.objects.new("cam", cam)
    obj.location = (0, 0, 10)
    bpy.context.scene.collection.objects.link(obj)
    bpy.context.scene.camera = obj
    return obj


def area_light(location, size, energy, target=(0, 0, 0)):
    light = bpy.data.lights.new("key", "AREA")
    light.size = size
    light.energy = energy
    obj = bpy.data.objects.new("key", light)
    obj.location = location
    bpy.context.scene.collection.objects.link(obj)
    look_at(obj, target)
    return obj


def look_at(obj, target):
    from mathutils import Vector
    d = Vector(target) - Vector(obj.location)
    obj.rotation_euler = d.to_track_quat("-Z", "Y").to_euler()


def shadow_floor(z=0.0, size=40):
    bpy.ops.mesh.primitive_plane_add(size=size, location=(0, 0, z))
    floor = bpy.context.active_object
    floor.is_shadow_catcher = True
    return floor


def material(name, colour, emission=None, strength=1.0, roughness=0.45, coat=0.0, metallic=0.0, specular=0.5):
    """A surface whose colour you can count on: mostly its own glow (so the
    picture shows the theme's colour), plus real highlights from the lights."""
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    p = m.node_tree.nodes["Principled BSDF"]
    p.inputs["Base Color"].default_value = colour
    p.inputs["Roughness"].default_value = roughness
    p.inputs["Metallic"].default_value = metallic
    p.inputs["Coat Weight"].default_value = coat
    p.inputs["Specular IOR Level"].default_value = specular
    if emission is not None:
        p.inputs["Emission Color"].default_value = emission
        p.inputs["Emission Strength"].default_value = strength
    return m


def save(name):
    os.makedirs(OUT, exist_ok=True)
    path = os.path.join(OUT, name + ".png")
    bpy.context.scene.render.filepath = path
    bpy.ops.render.render(write_still=True)
    print("rendered", os.path.relpath(path, ROOT))


def save_blend(name):
    bpy.ops.wm.save_as_mainfile(filepath=os.path.join(HERE, name + ".blend"), compress=True)


# ---------------------------------------------------------------- shapes

def rounded_slab(w, h, radius, depth, rim, top_mat, rim_mat, z=0.0):
    """A rounded rectangle with depth (units: 1 = 100 px), its top face one
    material and its bevelled rim another."""
    bpy.ops.mesh.primitive_plane_add(size=1, location=(0, 0, z))
    obj = bpy.context.active_object
    obj.scale = (w, h, 1)
    bpy.ops.object.transform_apply(scale=True)
    corners = obj.modifiers.new("corners", "BEVEL")
    corners.affect = "VERTICES"
    corners.width = radius
    corners.segments = 24
    solid = obj.modifiers.new("depth", "SOLIDIFY")
    solid.thickness = depth
    solid.offset = -1
    edge = obj.modifiers.new("rim", "BEVEL")
    edge.width = rim
    edge.segments = 6
    edge.limit_method = "ANGLE"
    edge.angle_limit = math.radians(50)
    edge.material = 1
    edge.harden_normals = True
    obj.data.materials.append(top_mat)
    obj.data.materials.append(rim_mat)
    bpy.ops.object.shade_smooth()
    return obj


# ---------------------------------------------------------------- frames

# Each frame is drawn at 2x with a margin for its shadow; the interface
# stretches the middle and keeps the corners (src/ui/frame.slint).
CARD = dict(w=128, h=128, radius=14, margin=16)
BUTTON = dict(w=96, h=72, radius=8, margin=8)


def centre_colour(path):
    """The colour in the middle of a rendered picture (sRGB, 0 to 1)."""
    import numpy as np
    img = bpy.data.images.load(path, check_existing=False)
    w, h = img.size
    px = np.array(img.pixels[:]).reshape(h, w, 4)
    c = px[h // 2 - 2:h // 2 + 2, w // 2 - 2:w // 2 + 2, :3].mean(axis=(0, 1))
    bpy.data.images.remove(img)
    return c


def frame(name, size, top, rim, target, depth=0.06, rim_w=0.012, shadow=0.5, lift=1.0):
    """Render a frame, then nudge the top face's glow until its middle is the
    theme's colour (`target`, hex): the lights add their own brightness."""
    k = 2  # twice the shown size
    m = size["margin"]
    W, H = size["w"] * k, size["h"] * k
    want = [int(target[i:i + 2], 16) / 255 for i in (0, 2, 4)]
    strength = top.get("strength", 1.0)
    for _ in range(3):
        s = fresh(W, H)
        top_mat = material(**dict(top, strength=strength))  # after the reset
        rim_mat = material(**rim)
        top_camera(W, H)
        inner_w = (size["w"] - 2 * m) * k / 100
        inner_h = (size["h"] - 2 * m) * k / 100
        rounded_slab(inner_w, inner_h, size["radius"] * k / 100, depth, rim_w, top_mat, rim_mat, z=depth)
        floor = shadow_floor(0.0)
        floor.hide_render = shadow <= 0
        # A broad light from the upper left: the top face glows evenly, the
        # rim catches it on the upper-left edges, a soft shadow falls lower
        # right.
        area_light((-1.6, 2.4, 4.2), 3.5, 160 * shadow * lift)
        fill = area_light((0, 0, 6), 6, 25 * lift)
        # Seen straight down, the face would mirror the fill light and turn
        # grey: it lights the face but isn't reflected in it.
        fill.visible_glossy = False
        save(name)
        got = centre_colour(os.path.join(OUT, name + ".png"))
        off = sum(want) / 3 - sum(got) / 3
        if abs(off) < 0.006:
            break
        # Linear-ish step on brightness (good enough within a few percent).
        strength = max(0.0, strength * (sum(want) / max(sum(got), 1e-3)) ** 1.6)
    print(f"  {name}: middle {''.join(f'{round(v * 255):02X}' for v in got)} (want {target})")


def frames(only_theme=None):
    for theme, t in THEMES.items():
        if only_theme and theme != only_theme:
            continue
        card = lin(t["card"])
        rim_plain = lin(t["border"])
        states = {
            "normal": rim_plain,
            "active": lin(t["accent"]),
            "warning": lin(t["warning"]),
            "error": lin(t["error"]),
        }
        for state, rim_colour in states.items():
            top = dict(name="card", colour=scale(card, 0.03), emission=card, strength=1.0, roughness=0.6, coat=0.05, specular=0.2)
            glow = 1.4 if state != "normal" else 1.0
            rim = dict(name="rim", colour=scale(rim_colour, 0.3), emission=rim_colour, strength=glow, roughness=0.3, coat=0.4)
            frame(f"card-{theme}-{state}", CARD, top, rim, t["card"], shadow=t["shadow"])
        # Buttons: normal, hover (a touch brighter), pressed (lower, darker).
        for kind, hexc in (("primary", t["accent"]), ("secondary", t["control"])):
            colour = lin(hexc)
            for state, k, depth in (("normal", 1.0, 0.05), ("hover", 1.1, 0.05), ("pressed", 0.88, 0.02)):
                c = scale(colour, k)
                want = "".join(f"{min(255, round(int(hexc[i:i + 2], 16) * k ** (1 / 2.2))):02X}" for i in (0, 2, 4))
                edge = lin(t["accent_dark"]) if kind == "primary" else lin(t["border"])
                top = dict(name="btn", colour=scale(c, 0.05), emission=c, strength=1.0, roughness=0.3, coat=0.35)
                rim = dict(name="btn-rim", colour=scale(edge, 0.3), emission=scale(edge, k), strength=1.0, roughness=0.3, coat=0.6)
                frame(f"button-{theme}-{kind}-{state}", BUTTON, top, rim, want, depth=depth,
                      rim_w=0.01, shadow=t["shadow"] * (0.5 if state == "pressed" else 1.0))


# ---------------------------------------------------------------- the lock

def import_lock(height=2.0, depth=0.35):
    """StowLock's logo as a solid: the lid and the body (with its keyhole)."""
    addon_utils.enable("io_curve_svg", default_set=True)
    bpy.ops.import_curve.svg(filepath=LOGO)
    parts = [o for o in bpy.data.objects if o.type == "CURVE"]
    tall = max(o.dimensions.y for o in parts)
    k = height / max(tall * 1.75, 1e-6)
    lid, body = sorted(parts, key=lambda o: o.dimensions.y)
    for o in parts:
        o.scale = (k, k, k)
        o.data.extrude = depth / k / 2
        o.data.bevel_depth = depth / k / 14
        o.data.bevel_resolution = 6
        o.data.resolution_u = 32
    lid_mat = material("lid", lin(EMERALD), lin(EMERALD), 0.55, roughness=0.18, coat=1.0)
    body_mat = material("body", lin(EMERALD_DARK), lin(EMERALD_DARK), 0.5, roughness=0.22, coat=1.0)
    lid.data.materials.append(lid_mat)
    body.data.materials.append(body_mat)
    # One solid, centred on its own middle, so it turns as one piece.
    bpy.ops.object.select_all(action="DESELECT")
    for o in parts:
        o.select_set(True)
    bpy.context.view_layer.objects.active = body
    bpy.ops.object.convert(target="MESH")
    bpy.ops.object.join()
    solid = bpy.context.active_object
    bpy.ops.object.origin_set(type="ORIGIN_GEOMETRY", center="BOUNDS")
    solid.location = (0, 0, 0)
    bpy.ops.object.shade_smooth()
    return [solid]


def lock():
    for px in (64, 128, 256, 512):
        s = fresh(px, px)
        parts = import_lock()
        for o in parts:
            o.rotation_euler = (math.radians(90 - 14), 0, math.radians(-16))
        cam = bpy.data.cameras.new("cam")
        cam.lens = 85
        obj = bpy.data.objects.new("cam", cam)
        obj.location = (0, -6.4, 0.65)
        s.collection.objects.link(obj)
        look_at(obj, (0, 0, 0))
        s.camera = obj
        area_light((-3, -4, 5), 4, 900)
        area_light((4, -2, 1), 3, 250)
        area_light((0, 4, 3), 3, 400)  # a rim from behind
        save(f"lock-{px}")
        if px == 512:
            save_blend("lock")


# ---------------------------------------------------------------- the hero

def hero():  # noqa: C901
    """The empty Stage: the lock on a pedestal, a zip parcel waiting beside
    it. Transparent, with a soft shadow, so it sits on either theme."""
    W, H = 960, 600
    s = fresh(W, H)
    # Less light from all round, so the floor's shadow stays a soft pool.
    s.world.node_tree.nodes["Background"].inputs[1].default_value = 0.0
    parts = import_lock(height=2.2)
    for o in parts:
        o.rotation_euler = (math.radians(90), 0, math.radians(-12))
        o.location.z += 0.36 + 1.1  # standing on the pedestal
        o.location.x += 0.7
    stone = material("pedestal", lin("1F2937"), lin("1F2937"), 0.3, roughness=0.65, coat=0.1, specular=0.25)
    edge = material("pedestal-edge", lin(EMERALD), lin(EMERALD), 1.2, roughness=0.3)
    ped = rounded_slab(3.0, 2.2, 0.35, 0.36, 0.05, stone, edge, z=0.36)
    ped.location.x = 0.7
    # The parcel: a box with a zip running across its lid.
    card = material("parcel", lin("C08A55"), lin("C08A55"), 0.35, roughness=0.75)
    tape = material("zip", lin("E5E7EB"), lin("E5E7EB"), 0.4, roughness=0.3, metallic=0.6)
    box = rounded_slab(1.15, 0.9, 0.08, 0.8, 0.03, card, card, z=0.8)
    box.location = (-1.65, -0.55, 0)
    box.rotation_euler = (0, 0, math.radians(18))
    bpy.ops.mesh.primitive_cube_add(size=1, location=(-1.65, -0.55, 0.81))
    zipper = bpy.context.active_object
    zipper.scale = (1.16, 0.12, 0.02)
    zipper.rotation_euler = (0, 0, math.radians(18))
    zipper.data.materials.append(tape)
    floor = shadow_floor(0.0, size=18)
    floor.location.x = 0.0
    cam = bpy.data.cameras.new("cam")
    cam.lens = 50
    obj = bpy.data.objects.new("cam", cam)
    obj.location = (0.6, -9.5, 4.6)
    s.collection.objects.link(obj)
    look_at(obj, (0.0, 0, 1.25))
    s.camera = obj
    area_light((-3, -4, 10), 3, 2200)
    # The fill and rim light the objects but cast no shadow of their own:
    # only the key light's soft shadow lands on the (invisible) floor.
    for loc, size, energy in (((5, -3, 3), 4, 380), ((0, 5, 4), 4, 600)):
        light = area_light(loc, size, energy)
        light.data.use_shadow = False
    save("hero")
    save_blend("hero")


# ---------------------------------------------------------------- small things

def orbs():
    """Status lights for the project list: ready, working, waiting, attention,
    failed."""
    for name, colour in (("ok", "34D399"), ("work", "60A5FA"), ("idle", "64748B"),
                         ("warning", "FBBF24"), ("error", "F87171")):
        s = fresh(48, 48)
        top_camera(48, 48)
        bpy.ops.mesh.primitive_uv_sphere_add(radius=0.17, segments=48, ring_count=24)
        bpy.ops.object.shade_smooth()
        c = lin(colour)
        bpy.context.active_object.data.materials.append(
            material(f"orb-{name}", scale(c, 0.4), c, 0.9, roughness=0.12, coat=1.0))
        area_light((-1, 1.5, 3), 1.2, 60)
        save(f"orb-{name}")


def seal():
    """The Ready card's mark: an emerald medal with a raised check."""
    s = fresh(192, 192)
    top_camera(192, 192)
    bpy.ops.mesh.primitive_cylinder_add(vertices=96, radius=0.78, depth=0.12, location=(0, 0, 0.06))
    disc = bpy.context.active_object
    bev = disc.modifiers.new("b", "BEVEL")
    bev.width = 0.05
    bev.segments = 6
    bpy.ops.object.shade_smooth()
    disc.data.materials.append(material("medal", lin(EMERALD_DARK), lin(EMERALD_DARK), 0.7, roughness=0.2, coat=1.0))
    curve = bpy.data.curves.new("check", "CURVE")
    curve.dimensions = "3D"
    curve.bevel_depth = 0.085
    curve.bevel_resolution = 6
    spline = curve.splines.new("POLY")
    spline.points.add(2)
    for p, (x, y) in zip(spline.points, [(-0.36, 0.02), (-0.1, -0.26), (0.4, 0.3)]):
        p.co = (x, y, 0.2, 1)
    check = bpy.data.objects.new("check", curve)
    s.collection.objects.link(check)
    curve.materials.append(material("check", lin("ECFDF5"), lin("ECFDF5"), 1.0, roughness=0.2, coat=0.6))
    shadow_floor(0.0)
    area_light((-1.5, 2, 4), 2.5, 180)
    area_light((0, 0, 6), 5, 60)
    save("seal-ready")


def backgrounds():
    """The window's backdrop: the theme's colour, lit softly from the upper
    left, with a faint dot grid. Opaque, shown behind everything."""
    for theme, t in THEMES.items():
        W, H = 1600, 1000
        s = fresh(W, H, transparent=False)
        top_camera(W, H)
        bpy.ops.mesh.primitive_plane_add(size=1)
        plane = bpy.context.active_object
        plane.scale = (W / 100, H / 100, 1)
        m = bpy.data.materials.new("bg")
        m.use_nodes = True
        nt = m.node_tree
        nodes, links = nt.nodes, nt.links
        nodes.clear()
        out = nodes.new("ShaderNodeOutputMaterial")
        emit = nodes.new("ShaderNodeEmission")
        coord = nodes.new("ShaderNodeTexCoord")
        # The soft light: a radial falloff from the upper left.
        sep = nodes.new("ShaderNodeSeparateXYZ")
        links.new(coord.outputs["Generated"], sep.inputs[0])
        dist = nodes.new("ShaderNodeVectorMath")
        dist.operation = "DISTANCE"
        dist.inputs[1].default_value = (0.15, 0.95, 0)
        links.new(coord.outputs["Generated"], dist.inputs[0])
        fall = nodes.new("ShaderNodeMapRange")
        fall.inputs["From Min"].default_value = 0.0
        fall.inputs["From Max"].default_value = 1.2
        lift = 1.0 if theme == "light" else 1.0
        fall.inputs["To Min"].default_value = 1.10 * lift
        fall.inputs["To Max"].default_value = 0.94
        links.new(dist.outputs["Value"], fall.inputs["Value"])
        # The dot grid, 24 px apart, one px dots, barely there.
        grid = nodes.new("ShaderNodeTexVoronoi")
        grid.inputs["Scale"].default_value = W / 48
        grid.inputs["Randomness"].default_value = 0.0
        links.new(coord.outputs["Generated"], grid.inputs["Vector"])
        dot = nodes.new("ShaderNodeMapRange")
        dot.inputs["From Min"].default_value = 0.0
        dot.inputs["From Max"].default_value = 0.06
        dot.inputs["To Min"].default_value = 1.12 if theme == "dark" else 0.965
        dot.inputs["To Max"].default_value = 1.0
        links.new(grid.outputs["Distance"], dot.inputs["Value"])
        mul = nodes.new("ShaderNodeMath")
        mul.operation = "MULTIPLY"
        links.new(fall.outputs["Result"], mul.inputs[0])
        links.new(dot.outputs["Result"], mul.inputs[1])
        rgb = nodes.new("ShaderNodeMix")
        rgb.data_type = "RGBA"
        rgb.blend_type = "MULTIPLY"
        rgb.inputs["Factor"].default_value = 1.0
        rgb.inputs[6].default_value = lin(t["bg"])
        comb = nodes.new("ShaderNodeCombineXYZ")
        for i in range(3):
            links.new(mul.outputs[0], comb.inputs[i])
        links.new(comb.outputs[0], rgb.inputs[7])
        links.new(rgb.outputs[2], emit.inputs["Color"])
        links.new(emit.outputs[0], out.inputs["Surface"])
        plane.data.materials.append(m)
        s.cycles.samples = 16
        save(f"background-{theme}")


JOBS = {"frames": frames, "lock": lock, "hero": hero, "orbs": orbs, "seal": seal,
        "backgrounds": backgrounds}

if __name__ == "__main__":
    wanted = sys.argv[1:] or list(JOBS)
    for name in wanted:
        JOBS[name]()
