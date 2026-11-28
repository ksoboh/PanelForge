"""Skull Spin: renders a Voronoi lattice skull that looks at you and turns its head side to side (seamless loop).

    blender -b --factory-startup -P make_skull.py                 full loop into ../anim/skull (+ model/skull.blend)
    blender -b --factory-startup -P make_skull.py -- stills DIR   front and both end-of-turn stills into DIR

The model is third-party and NOT in the repo (non-commercial licence, see LICENSE-model.txt): put your own copy of
"Biggest skull" (MakerWorld) at model/skull-v3.stl. It is imported as mesh data only, rendered as-is (open cells,
struts, teeth), smooth shaded.
Look: dark glossy grey with a teal silk sheen on the highlights, soft key light, weak cool rim, pure black background.
EEVEE at 4x the frame size, box-filtered down in linear light: crisp struts, no shimmer. No motion blur.
"""
import bpy, math, os, sys
import numpy as np
from mathutils import Matrix, Vector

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
    b.inputs["Base Color"].default_value = (0.036, 0.09, 0.106, 1)
    b.inputs["Metallic"].default_value = 0.85
    b.inputs["Roughness"].default_value = 0.30
    ob.data.materials.append(mat)

    # lights stay with the camera; the skull turns, so highlights slide across the struts
    for name, loc, size, energy, col in (("key", (-2.6, -3.2, 2.6), 6.0, 780, (1.0, 0.98, 0.95)),
                                         ("fill", (2.8, -3.0, 0.2), 4.0, 72, (0.85, 0.92, 1.0)),
                                         ("rim_r", (2.6, 3.0, 1.0), 3.0, 150, (0.55, 0.80, 1.0)),
                                         ("rim_l", (-2.6, 3.0, 0.8), 3.0, 100, (0.55, 0.80, 1.0)),
                                         ("top", (0.0, 0.6, 4.0), 3.0, 80, (1.0, 1.0, 1.0))):
        ld = bpy.data.lights.new(name, "AREA")
        ld.size, ld.energy, ld.color = size, energy, col
        lo = link(name, ld)
        lo.location = loc
        lo.rotation_euler = (-Vector(loc)).to_track_quat("-Z", "Y").to_euler()

    # frame it so every pose of the sway fits: screen x and y of all vertices over the yaw range, camera tilt included
    co = np.zeros(len(ob.data.vertices) * 3)
    ob.data.vertices.foreach_get("co", co)
    co = co.reshape(-1, 3)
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
    cam_data.ortho_scale = max((v.max() - v.min()) * MARGIN, 2 * max(xs) * MARGIN * H / W)
    cam = link("Cam", cam_data)
    d = Vector((0, -math.cos(e), math.sin(e)))
    cam.location = Vector((0, 0, (v.max() + v.min()) / 2 / math.cos(e))) + d * 20
    cam.rotation_euler = (-d).to_track_quat("-Z", "Y").to_euler()
    sc.camera = cam
    return sc


def shoot(sc, path, keep_hi=False):
    """Render at SS x, box-filter down in linear light onto black, save an 8-bit RGB PNG."""
    tmp = path + ".hi.png"
    sc.render.filepath = tmp
    bpy.ops.render.render(write_still=True)
    img = bpy.data.images.load(tmp)
    a = np.array(img.pixels[:], dtype=np.float64).reshape(H * SS, W * SS, 4)
    bpy.data.images.remove(img)
    if not keep_hi:
        os.remove(tmp)
    rgb = np.where(a[..., :3] <= 0.04045, a[..., :3] / 12.92, ((a[..., :3] + 0.055) / 1.055) ** 2.4)
    lin = (rgb * a[..., 3:]).reshape(H, SS, W, SS, 3).mean(axis=(1, 3))     # premultiplied over black
    srgb = np.where(lin <= 0.0031308, lin * 12.92, 1.055 * np.power(np.clip(lin, 0, 1), 1 / 2.4) - 0.055)
    srgb = np.round(np.clip(srgb, 0, 1) * 255) / 255
    out = bpy.data.images.new("out", W, H, alpha=False)
    out.pixels.foreach_set(np.concatenate([srgb, np.ones((H, W, 1))], -1).astype(np.float32).ravel())
    out.filepath_raw, out.file_format = path, "PNG"
    out.save()
    bpy.data.images.remove(out)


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
    args = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    bpy.ops.wm.read_factory_settings(use_empty=True)
    bpy.context.preferences.filepaths.save_version = 0                    # no .blend1 backup
    ob = load_skull()
    sc = setup_scene(ob)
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
