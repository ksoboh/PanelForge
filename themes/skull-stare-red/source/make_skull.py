"""Skull Stare Red: a still Voronoi lattice skull fills the screen and stares at you; its eyes glow and pulse.

    blender -b --factory-startup -P make_skull.py            skull-stare-red: the eyes shift light red <-> dark red
    blender -b --factory-startup -P make_skull.py -- dim     skull-stare, a local variant in model/skull-stare (never published):
                                                              the red glow pulses bright <-> dim

Writes into the theme folder:  images/skull.png  the still skull, 320x480, see-through over the eyes
                               anim/eyes/000.png .. 023.png  only the eye strip (the theme's [animation] area)
and prints the area for theme.toml plus the loop checks (seam, 16 px tiles changed per frame).

The model is third-party and NOT in the repo (non-commercial licence, see LICENSE-model.txt): put your own copy of
"Biggest skull" (MakerWorld) at model/skull-v3.stl. It is imported as mesh data only, rendered as-is (open cells,
struts, teeth), smooth shaded, glossy grey, pure black background.
EEVEE at 3x the frame size, box-filtered down in linear light. No motion blur.
"""
import bpy, bmesh, math, os, sys
import numpy as np
from mathutils import Euler, Matrix, Vector

HERE = os.path.dirname(os.path.abspath(__file__))
MODEL = os.path.join(HERE, "model", "skull-v3.stl")
W, H, N, SS = 320, 480, 24, 3     # full screen; 24 frames = one pulse (6 s at 4 fps)
ELEV = 12                         # camera a little above, looking down
TURN = (20, 0, 0)                 # skull tipped 20 degrees forward (x = nod, y = head tilt, z = turn) so it looks at you
MARGIN = 1.01                     # chin to crown fills the height; the sides may run off the screen
EYES = [(-0.33, -0.45, 0.14), (0.33, -0.45, 0.14)]   # inside the sockets (ray-cast from the front: face -0.78, socket back -0.31)
EYE_BOX = 0.34                    # half-size of the area around each eye that may change (scene units)
EYE_RED = (1.0, 0.05, 0.015)      # "dim" pulse colour (linear RGB)
EYE_LIGHT, EYE_DARK = (1.0, 0.10, 0.035), (0.42, 0.0, 0.004)   # default pulse: the colour shifts between these


def link(name, data):
    ob = bpy.data.objects.new(name, data)
    bpy.context.scene.collection.objects.link(ob)
    return ob


def load_skull():
    """The STL (upright, facing -Y): centred, 2 units tall, smooth shaded, tipped forward by TURN."""
    bpy.ops.wm.stl_import(filepath=MODEL)
    ob = bpy.context.selected_objects[0]
    me = ob.data
    co = np.zeros(len(me.vertices) * 3)
    me.vertices.foreach_get("co", co)
    co = co.reshape(-1, 3)
    lo, hi = co.min(0), co.max(0)
    me.transform(Matrix.Scale(2.0 / (hi[2] - lo[2]), 4) @ Matrix.Translation(-Vector((lo + hi) / 2)))
    me.shade_smooth()
    ob.rotation_euler = [math.radians(a) for a in TURN]
    return ob


def setup_scene(ob):
    sc = bpy.context.scene
    sc.render.engine = "BLENDER_EEVEE" if "BLENDER_EEVEE" in [e.identifier for e in
                                                              bpy.types.RenderSettings.bl_rna.properties["engine"].enum_items] else "BLENDER_EEVEE_NEXT"
    sc.eevee.taa_render_samples = 64
    sc.view_settings.view_transform = "AgX"                                # highlights roll off instead of clipping
    sc.world = bpy.data.worlds.new("Black")
    sc.world.color = (0, 0, 0)
    sc.render.film_transparent = True                                      # composited onto black after downscaling
    sc.render.resolution_x, sc.render.resolution_y, sc.render.resolution_percentage = W * SS, H * SS, 100
    sc.render.image_settings.file_format, sc.render.image_settings.color_mode = "PNG", "RGBA"

    mat = bpy.data.materials.new("GlossyGrey")
    mat.use_nodes = True
    b = mat.node_tree.nodes["Principled BSDF"]
    b.inputs["Base Color"].default_value = (0.075, 0.075, 0.08, 1)
    b.inputs["Metallic"].default_value = 0.85
    b.inputs["Roughness"].default_value = 0.30
    ob.data.materials.append(mat)

    for name, loc, size, energy, col in (("key", (-2.6, -3.2, 2.6), 6.0, 780, (1.0, 0.98, 0.95)),   # soft key, upper front left
                                         ("fill", (2.8, -3.0, 0.2), 4.0, 72, (0.85, 0.92, 1.0)),
                                         ("rim_r", (2.6, 3.0, 1.0), 3.0, 150, (0.9, 0.92, 1.0)),     # weak rims
                                         ("rim_l", (-2.6, 3.0, 0.8), 3.0, 100, (0.9, 0.92, 1.0)),
                                         ("top", (0.0, 0.6, 4.0), 3.0, 80, (1.0, 1.0, 1.0))):
        ld = bpy.data.lights.new(name, "AREA")
        ld.size, ld.energy, ld.color = size, energy, col
        lo = link(name, ld)
        lo.location = loc
        lo.rotation_euler = (-Vector(loc)).to_track_quat("-Z", "Y").to_euler()

    # chin to crown fills the screen height (the skull as posed, seen with the camera tilt)
    co = np.zeros(len(ob.data.vertices) * 3)
    ob.data.vertices.foreach_get("co", co)
    co = co.reshape(-1, 3) @ np.array(Euler([math.radians(a) for a in TURN]).to_matrix()).T
    e = math.radians(ELEV)
    v = co[:, 2] * math.cos(e) + co[:, 1] * math.sin(e)
    cam_data = bpy.data.cameras.new("Cam")
    cam_data.type, cam_data.sensor_fit = "ORTHO", "VERTICAL"
    cam_data.ortho_scale = (v.max() - v.min()) * MARGIN
    cam = link("Cam", cam_data)
    d = Vector((0, -math.cos(e), math.sin(e)))
    cam.location = Vector((0, 0, (v.max() + v.min()) / 2 / math.cos(e))) + d * 20
    cam.rotation_euler = (-d).to_track_quat("-Z", "Y").to_euler()
    sc.camera = cam
    return sc


def render_lin(sc):
    """Render at SS x and box-filter down in linear light, premultiplied over black: an H x W x 3 array, top row first."""
    tmp = os.path.join(bpy.app.tempdir, "skull_frame.png")
    sc.render.filepath = tmp
    bpy.ops.render.render(write_still=True)
    img = bpy.data.images.load(tmp)
    a = np.array(img.pixels[:], dtype=np.float64).reshape(H * SS, W * SS, 4)
    bpy.data.images.remove(img)
    os.remove(tmp)
    rgb = np.where(a[..., :3] <= 0.04045, a[..., :3] / 12.92, ((a[..., :3] + 0.055) / 1.055) ** 2.4)
    return (rgb * a[..., 3:]).reshape(H, SS, W, SS, 3).mean(axis=(1, 3))[::-1]


def save_png(lin, path, alpha=None):
    """Linear RGB (top row first) -> 8-bit PNG; with alpha (0/1 per pixel) an RGBA PNG."""
    h, w = lin.shape[:2]
    srgb = np.where(lin <= 0.0031308, lin * 12.92, 1.055 * np.power(np.clip(lin, 0, 1), 1 / 2.4) - 0.055)
    srgb = np.round(np.clip(srgb, 0, 1) * 255) / 255
    a = np.ones((h, w, 1)) if alpha is None else alpha
    out = bpy.data.images.new("out", w, h, alpha=alpha is not None)
    out.pixels.foreach_set(np.concatenate([srgb, a], -1)[::-1].astype(np.float32).ravel())
    out.filepath_raw, out.file_format = path, "PNG"
    if alpha is not None:
        bpy.context.scene.render.image_settings.color_mode = "RGBA"
    out.save()
    bpy.data.images.remove(out)


def add_eyes(skull):
    """A small glowing ball and a short-range light in each socket, parented to the skull."""
    mat = bpy.data.materials.new("EyeGlow")
    mat.use_nodes = True
    nt = mat.node_tree
    nt.nodes.clear()
    em = nt.nodes.new("ShaderNodeEmission")
    nt.links.new(em.outputs[0], nt.nodes.new("ShaderNodeOutputMaterial").inputs[0])
    lights = []
    for p in EYES:
        bm = bmesh.new()
        bmesh.ops.create_icosphere(bm, subdivisions=3, radius=0.06)
        me = bpy.data.meshes.new("Eye")
        bm.to_mesh(me)
        bm.free()
        me.materials.append(mat)
        me.shade_smooth()
        e = link("Eye", me)
        e.parent, e.location = skull, p
        ld = bpy.data.lights.new("EyeLight", "POINT")
        ld.shadow_soft_size = 0.05
        ld.use_custom_distance, ld.cutoff_distance = True, EYE_BOX     # red light stays inside the eye box
        lo = link("EyeLight", ld)
        lo.parent, lo.location = skull, (p[0], p[1] - 0.12, p[2])
        lights.append(ld)
    return em, lights


def blur(a, r):
    """Three box blurs of radius r (close to a gaussian), per channel, edges clamped."""
    for _ in range(3):
        for ax in (0, 1):
            pad = [(0, 0)] * a.ndim
            pad[ax] = (r, r)
            c = np.cumsum(np.pad(a, pad, mode="edge"), axis=ax)
            c = np.concatenate([np.zeros_like(np.take(c, [0], axis=ax)), c], axis=ax)
            a = (np.take(c, range(2 * r + 1, c.shape[ax]), axis=ax) - np.take(c, range(0, c.shape[ax] - 2 * r - 1), axis=ax)) / (2 * r + 1)
    return a


def eye_strip(sc, skull):
    """The [animation] area: one 16 px tile aligned box around both eyes (x, y, w, h)."""
    from bpy_extras.object_utils import world_to_camera_view
    bpy.context.view_layer.update()
    half = EYE_BOX / sc.camera.data.ortho_scale * H
    pts = [world_to_camera_view(sc, sc.camera, skull.matrix_world @ Vector(p)) for p in EYES]
    x0 = max(0, int(min(p.x * W for p in pts) - half) // 16 * 16)
    x1 = min(W, -(-int(max(p.x * W for p in pts) + half) // 16) * 16)
    y0 = max(0, int(min((1 - p.y) * H for p in pts) - half) // 16 * 16)
    y1 = min(H, -(-int(max((1 - p.y) * H for p in pts) + half) // 16) * 16)
    return x0, y0, x1 - x0, y1 - y0


def stare(sc, skull, pulse, theme_dir):
    em, lights = add_eyes(skull)
    x, y, w, h = eye_strip(sc, skull)

    def glow(k):                                                            # k = 0 .. 1 along the pulse; None = eyes off
        if pulse == "dim":                                                  # dim red glow .. full glow
            col, strength, energy = EYE_RED, 0.9 + 1.6 * (k or 0), 8 + 24 * (k or 0)
        else:                                                               # same strength, the colour pulses
            col, strength, energy = [d + (l - d) * (k or 0) for l, d in zip(EYE_LIGHT, EYE_DARK)], 1.8, 22
        em.inputs["Color"].default_value = (*col, 1)
        em.inputs["Strength"].default_value = 0 if k is None else strength
        for ld in lights:
            ld.color, ld.energy = col, 0 if k is None else energy
        return render_lin(sc)[y:y + h, x:x + w]

    off = glow(None)                                                        # the halo is measured against eyes off,
    halo = lambda f: blur(np.clip(f - off, 0, None), 8) * 2.2               # so even the darkest phase shines
    os.makedirs(os.path.join(theme_dir, "images"), exist_ok=True)
    skull_still = render_lin(sc)                                            # eyes are still at "off" settings here
    hole = np.ones((H, W, 1))
    hole[y:y + h, x:x + w] = 0                                              # the animation shows through here
    save_png(skull_still, os.path.join(theme_dir, "images", "skull.png"), alpha=hole)
    out = os.path.join(theme_dir, "anim", "eyes")
    os.makedirs(out, exist_ok=True)
    for old in os.listdir(out):
        if old.endswith(".png"):
            os.remove(os.path.join(out, old))
    frames = []
    for n in range(N):
        f = glow(0.5 - 0.5 * math.cos(2 * math.pi * n / N))                 # periodic: frame N == frame 0
        frames.append(f + halo(f))
        save_png(frames[-1], os.path.join(out, f"{n:03d}.png"))
    check_loop(frames, (x, y, w, h))


def check_loop(frames, area):
    """Seam: last->first change vs. a normal step. Cost: 16 px screen tiles that change per frame."""
    q = [np.round(np.clip(f, 0, 1) ** (1 / 2.2) * 255).astype(np.int16) for f in frames]
    steps = [np.abs(q[(n + 1) % N] - q[n]).mean() for n in range(N)]
    x, y, w, h = area
    assert x % 16 == 0 and y % 16 == 0 and w % 16 == 0 and h % 16 == 0     # tiles line up with the screen's
    tiles = [int((np.abs(q[(n + 1) % N] - q[n]).max(axis=2) > 0).reshape(h // 16, 16, w // 16, 16)
                 .any(axis=(1, 3)).sum()) for n in range(N)]
    worst = max(tiles)
    secs = worst * 256 * 2 / 255_000                                       # RGB565, 255 KB/s measured on a Turing 3.5" rev A
    print(f"area = [{x}, {y}, {w}, {h}]")
    print(f"seam step {steps[-1]:.2f} vs mean step {np.mean(steps[:-1]):.2f} (max {max(steps[:-1]):.2f})")
    print(f"tiles changed per frame: max {worst} of {(w // 16) * (h // 16)} = {100 * worst * 256 / (W * H):.0f}% of the screen; "
          f"worst frame ~{secs * 1000:.0f} ms -> ~{1 / secs:.1f} fps")


def main():
    args = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    pulse = "dim" if args[:1] == ["dim"] else "red"
    bpy.ops.wm.read_factory_settings(use_empty=True)
    skull = load_skull()
    sc = setup_scene(skull)
    stare(sc, skull, pulse, os.path.join(HERE, "model", "skull-stare") if pulse == "dim" else os.path.dirname(HERE))


main()
