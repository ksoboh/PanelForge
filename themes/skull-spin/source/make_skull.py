"""Skull Spin: renders a Voronoi lattice skull that looks at you and turns its head side to side (seamless loop).

    blender -b --factory-startup -P make_skull.py                 full loop into ../anim/skull (+ model/skull.blend)
    blender -b --factory-startup -P make_skull.py -- stills DIR   front and both end-of-turn stills into DIR

The model is third-party and NOT in the repo (non-commercial licence, see LICENSE-model.txt): put your own copy of
"Biggest skull" (MakerWorld) at model/skull-v3.stl. It is imported as mesh data only, rendered as-is (open cells,
struts, teeth), smooth shaded.
Look: dark glossy grey with a teal silk sheen on the highlights, soft key light, weak cool rim, pure black background.
EEVEE at 4x the frame size, box-filtered down in linear light: crisp struts, no shimmer. No motion blur.
"""
import bpy, bmesh, math, os, sys
import numpy as np
from mathutils import Euler, Matrix, Vector

HERE = os.path.dirname(os.path.abspath(__file__))
MODEL = os.path.join(HERE, "model", "skull-v3.stl")
OUT = os.path.join(os.path.dirname(HERE), "anim", "skull")
W, H, N = 256, 224, 48            # frame size = theme area; 48 frames = one full turn (7.5 degrees a frame)
SS = 4                            # supersampling factor
AREA_XY = (32, 128)               # where the area sits on the 320x480 screen (16 px tile aligned)
ELEV = 12                         # camera a little above, looking down (like Khalid's photo of the print)
YAW0 = 0                          # frame 0: the skull looks straight at the viewer
SWAY = 35                         # head turn: yaw = SWAY * sin(2 pi n / N), like a person looking around
MARGIN = 1.03                     # framing slack around the widest pose
FILL_HEIGHT = False               # skull-stare: fit chin to crown only, the sides may run off the screen
SKULL_COLOR, RIM_COLOR = (0.036, 0.09, 0.106), (0.55, 0.80, 1.0)   # teal silk (skull-spin); skull-stare uses plain grey


def link(name, data):
    ob = bpy.data.objects.new(name, data)
    bpy.context.scene.collection.objects.link(ob)
    return ob


def load_skull():
    """The STL (already upright, facing -Y): centred on its footprint, 2 units tall, smooth shaded."""
    bpy.ops.wm.stl_import(filepath=MODEL)
    ob = bpy.context.selected_objects[0]
    ob.name = "Skull"
    me = ob.data
    co = np.zeros(len(me.vertices) * 3)
    me.vertices.foreach_get("co", co)
    co = co.reshape(-1, 3)
    lo, hi = co.min(0), co.max(0)
    me.transform(Matrix.Scale(2.0 / (hi[2] - lo[2]), 4) @ Matrix.Translation(-Vector((lo + hi) / 2)))
    me.shade_smooth()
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

    mat = bpy.data.materials.new("SilkGrey")                               # dark grey, teal sheen where light hits
    mat.use_nodes = True
    b = mat.node_tree.nodes["Principled BSDF"]
    b.inputs["Base Color"].default_value = (*SKULL_COLOR, 1)
    b.inputs["Metallic"].default_value = 0.85
    b.inputs["Roughness"].default_value = 0.30
    ob.data.materials.append(mat)

    # lights stay with the camera; the skull turns, so highlights slide across the struts
    for name, loc, size, energy, col in (("key", (-2.6, -3.2, 2.6), 6.0, 780, (1.0, 0.98, 0.95)),
                                         ("fill", (2.8, -3.0, 0.2), 4.0, 72, (0.85, 0.92, 1.0)),
                                         ("rim_r", (2.6, 3.0, 1.0), 3.0, 150, RIM_COLOR),
                                         ("rim_l", (-2.6, 3.0, 0.8), 3.0, 100, RIM_COLOR),
                                         ("top", (0.0, 0.6, 4.0), 3.0, 80, (1.0, 1.0, 1.0))):
        ld = bpy.data.lights.new(name, "AREA")
        ld.size, ld.energy, ld.color = size, energy, col
        lo = link(name, ld)
        lo.location = loc
        lo.rotation_euler = (-Vector(loc)).to_track_quat("-Z", "Y").to_euler()

    # frame it so every pose of the sway fits: screen x and y of all vertices over the yaw range, camera tilt included
    co = np.zeros(len(ob.data.vertices) * 3)
    ob.data.vertices.foreach_get("co", co)
    co = co.reshape(-1, 3) @ np.array(Euler([math.radians(a) for a in STARE_TURN]).to_matrix()).T
    e = math.radians(ELEV)
    xs, vs = [], []
    for t in np.radians(np.linspace(-SWAY, SWAY, 15)):
        xr = co[:, 0] * math.cos(t) - co[:, 1] * math.sin(t)
        yr = co[:, 0] * math.sin(t) + co[:, 1] * math.cos(t)
        xs.append(np.abs(xr).max())
        vs += [(co[:, 2] * math.cos(e) + yr * math.sin(e)).min(), (co[:, 2] * math.cos(e) + yr * math.sin(e)).max()]
    v = np.array(vs)
    cam_data = bpy.data.cameras.new("Cam")
    cam_data.type, cam_data.sensor_fit = "ORTHO", "VERTICAL"
    cam_data.ortho_scale = (v.max() - v.min()) * MARGIN                    # chin to crown fills the height
    if not FILL_HEIGHT:                                                    # ...and the widest pose fits the width too
        cam_data.ortho_scale = max(cam_data.ortho_scale, 2 * max(xs) * MARGIN * H / W)
    cam = link("Cam", cam_data)
    d = Vector((0, -math.cos(e), math.sin(e)))
    cam.location = Vector((0, 0, (v.max() + v.min()) / 2 / math.cos(e))) + d * 20
    cam.rotation_euler = (-d).to_track_quat("-Z", "Y").to_euler()
    sc.camera = cam
    return sc


def render_lin(sc, keep=None):
    """Render at SS x and box-filter down in linear light, premultiplied over black: an H x W x 3 linear array.
    keep = path to keep the full-size render at (else a temp file)."""
    tmp = keep or os.path.join(bpy.app.tempdir, "skull_frame.png")
    sc.render.filepath = tmp
    bpy.ops.render.render(write_still=True)
    img = bpy.data.images.load(tmp)
    a = np.array(img.pixels[:], dtype=np.float64).reshape(H * SS, W * SS, 4)
    bpy.data.images.remove(img)
    if not keep:
        os.remove(tmp)
    rgb = np.where(a[..., :3] <= 0.04045, a[..., :3] / 12.92, ((a[..., :3] + 0.055) / 1.055) ** 2.4)
    return (rgb * a[..., 3:]).reshape(H, SS, W, SS, 3).mean(axis=(1, 3))[::-1]   # top row first


def save_png(lin, path):
    srgb = np.where(lin <= 0.0031308, lin * 12.92, 1.055 * np.power(np.clip(lin, 0, 1), 1 / 2.4) - 0.055)
    srgb = np.round(np.clip(srgb, 0, 1) * 255) / 255
    out = bpy.data.images.new("out", W, H, alpha=False)
    out.pixels.foreach_set(np.concatenate([srgb[::-1], np.ones((H, W, 1))], -1).astype(np.float32).ravel())
    out.filepath_raw, out.file_format = path, "PNG"
    out.save()
    bpy.data.images.remove(out)


def shoot(sc, path, keep_hi=False):
    save_png(render_lin(sc, path + ".hi.png" if keep_hi else None), path)


# ---------- skull-stare: the skull holds still, its eyes glow red and pulse ----------

STARE_OUT = os.path.join(os.path.dirname(os.path.dirname(HERE)), "skull-stare", "anim", "eyes")
EYES = [(-0.33, -0.45, 0.14), (0.33, -0.45, 0.14)]   # inside the sockets (ray-cast from the front: face -0.78, socket back -0.31)
EYE_RED = (1.0, 0.05, 0.015)
EYE_BOX = 0.34                                       # half-size of the area around each eye that may change (scene units)
STARE_TURN = (20, 0, 0)                              # skull pose for skull-stare, degrees about x (nod), y (head tilt), z (turn)


def add_eyes(skull):
    mat = bpy.data.materials.new("EyeGlow")
    mat.use_nodes = True
    nt = mat.node_tree
    nt.nodes.clear()
    em = nt.nodes.new("ShaderNodeEmission")
    nt.links.new(em.outputs[0], nt.nodes.new("ShaderNodeOutputMaterial").inputs[0])
    em.inputs["Color"].default_value = (*EYE_RED, 1)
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
        ld.color, ld.shadow_soft_size = EYE_RED, 0.05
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


def stare(sc, skull, preview=None):
    from bpy_extras.object_utils import world_to_camera_view
    em, lights = add_eyes(skull)
    skull.rotation_euler = [math.radians(a) for a in STARE_TURN]
    bpy.context.view_layer.update()
    mask = np.zeros((H, W, 1))
    half = EYE_BOX / sc.camera.data.ortho_scale * H
    for p in EYES:
        c = world_to_camera_view(sc, sc.camera, skull.matrix_world @ Vector(p))
        cx, cy = c.x * W, (1 - c.y) * H
        mask[int(cy - half):int(cy + half), int(cx - half):int(cx + half)] = 1
    def glow(k):
        em.inputs["Strength"].default_value = 0.3 + 2.2 * k                # low enough to stay red, not blow out to white
        for ld in lights:
            ld.energy = 2 + 30 * k
        return render_lin(sc)
    if preview:                                                             # one still, eyes at full glow
        f, base = glow(1.0), glow(0.0)
        save_png(np.where(mask > 0, f + blur(np.clip(f - base, 0, None), 8) * 2.2 * mask, base), preview)
        return
    base = glow(0.0)                                                        # frame 0: eyes at their dimmest
    os.makedirs(OUT, exist_ok=True)
    for old in os.listdir(OUT):
        if old.endswith(".png"):
            os.remove(os.path.join(OUT, old))
    for n in range(N):
        k = 0.5 - 0.5 * math.cos(2 * math.pi * n / N)                       # periodic: frame N == frame 0
        f = base if n == 0 else glow(k)
        bloom = blur(np.clip(f - base, 0, None), 8) * 2.2                   # soft red halo, grows with the pulse
        save_png(np.where(mask > 0, f + bloom * mask, base), os.path.join(OUT, f"{n:03d}.png"))


def check_loop():
    """Seam: last->first change vs. a normal step. Cost: 16 px screen tiles that change per frame."""
    frames = []
    for n in range(N):
        img = bpy.data.images.load(os.path.join(OUT, f"{n:03d}.png"))
        a = np.array(img.pixels[:], dtype=np.float32).reshape(H, W, 4)[::-1, :, :3]
        frames.append(np.round(a * 255).astype(np.int16))
        bpy.data.images.remove(img)
    steps = [np.abs(frames[(n + 1) % N] - frames[n]).mean() for n in range(N)]
    ax, ay = AREA_XY
    assert ax % 16 == 0 and ay % 16 == 0 and W % 16 == 0 and H % 16 == 0      # tiles line up with the area
    tiles = [int((np.abs(frames[(n + 1) % N] - frames[n]).max(axis=2) > 0).reshape(H // 16, 16, W // 16, 16)
                 .any(axis=(1, 3)).sum()) for n in range(N)]
    worst = max(tiles)
    secs = worst * 256 * 2 / 255_000                                       # RGB565, 255 KB/s measured on rev A
    print(f"seam step {steps[-1]:.2f} vs mean step {np.mean(steps[:-1]):.2f} (max {max(steps[:-1]):.2f})")
    print(f"tiles changed per frame: mean {np.mean(tiles):.0f}, max {worst} of {(W // 16) * (H // 16)} in the area "
          f"= {100 * worst * 256 / (320 * 480):.0f}% of the screen; worst frame ~{secs * 1000:.0f} ms -> ~{1 / secs:.1f} fps")


def pose(ob, deg):
    ob.rotation_euler = (0, 0, math.radians(deg))


def main():
    global W, H, N, OUT, AREA_XY, SWAY, STARE_TURN, FILL_HEIGHT, MARGIN, SKULL_COLOR, RIM_COLOR
    args = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    if args[:1] == ["stare"]:                                              # skull-stare: full screen, still skull, eyes pulse
        W, H, N, OUT, AREA_XY, SWAY, FILL_HEIGHT, MARGIN = 320, 480, 24, STARE_OUT, (0, 0), 0, True, 1.01
        SKULL_COLOR, RIM_COLOR = (0.075, 0.075, 0.08), (0.9, 0.92, 1.0)
        STARE_TURN = tuple(float(a) for a in args[1:4]) if len(args) >= 4 else STARE_TURN   # -- stare NOD TILT TURN [PREVIEW.png]
    bpy.ops.wm.read_factory_settings(use_empty=True)
    bpy.context.preferences.filepaths.save_version = 0                    # no .blend1 backup
    ob = load_skull()
    sc = setup_scene(ob)
    if args[:1] == ["stare"]:
        stare(sc, ob, args[4] if len(args) > 4 else None)
        if len(args) <= 4:
            check_loop()
        return
    if args[:1] == ["stills"]:
        os.makedirs(args[1], exist_ok=True)
        for name, deg in (("front", 0), ("turn-left", -SWAY), ("turn-right", SWAY)):
            pose(ob, deg)
            shoot(sc, os.path.join(args[1], f"{name}.png"), keep_hi=True)
        return
    os.makedirs(OUT, exist_ok=True)
    for old in os.listdir(OUT):
        if old.endswith(".png"):
            os.remove(os.path.join(OUT, old))
    for n in range(N):
        pose(ob, YAW0 + SWAY * math.sin(2 * math.pi * n / N))             # periodic: frame N == frame 0
        shoot(sc, os.path.join(OUT, f"{n:03d}.png"))
    bpy.ops.wm.save_as_mainfile(filepath=os.path.join(HERE, "model", "skull.blend"), compress=True)   # holds the model mesh
    check_loop()


main()
