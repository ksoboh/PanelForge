"""Generate byte-stream fixtures for the PanelForge screen drivers.

Each driver's send path is transcribed by hand from mathoudebine/turing-smart-screen-python
(library/lcd/*.py, GPL-3.0), keeping upstream's own PIL calls (crop/rotate/tobytes) so
image handling is checked against real PIL, independently of the Rust port.
Upstream code itself is not imported or run.

Run:   py -3.13 crates/panels/fixtures/gen_fixtures.py      (needs Pillow + numpy; openssl on PATH)
Writes crates/panels/fixtures/streams.txt: "<case> <len> <fnv1a64> <first 32 bytes hex>".
The Rust test `fixtures_test.rs` replays the same cases through each driver and compares.
"""
import os
import shutil
import subprocess
from math import ceil

import numpy as np
from PIL import Image

OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "streams.txt")
ORIENTS = {"portrait": 0, "landscape": 2, "reverse-portrait": 1, "reverse-landscape": 3}
P, L, RP, RL = 0, 2, 1, 3
RECT_A = (5, 7, 13, 9)  # x, y, w, h
RECT_B = (1, 2, 2, 2)
cases = []


def fnv(data: bytes) -> str:
    h = 0xCBF29CE484222325
    for b in data:
        h = ((h ^ b) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return f"{h:016x}"


def case(name: str, data: bytes):
    cases.append(f"{name} {len(data)} {fnv(data)} {data[:32].hex()}")


def frame(w: int, h: int) -> Image.Image:
    """Same pattern as fixtures_test.rs::frame."""
    y, x = np.mgrid[0:h, 0:w].astype(np.uint32)
    a = np.stack([(x * 7 + y * 3) & 255, (x * 5 ^ y * 11) & 255, (x + y * 13) & 255, np.full_like(x, 255)], -1)
    return Image.fromarray(a.astype(np.uint8), "RGBA")


def region(img: Image.Image, r) -> Image.Image:
    x, y, w, h = r
    return img.crop((x, y, x + w, y + h))


def size(native, o):
    w, h = native
    return (w, h) if o in (P, RP) else (h, w)


# ---- serialize.py ----
def rgb565(image, endianness):
    rgb = np.asarray(image).reshape((image.size[1] * image.size[0], -1))
    r = rgb[:, 0].astype(np.uint16) >> 3
    g = rgb[:, 1].astype(np.uint16) >> 2
    b = rgb[:, 2].astype(np.uint16) >> 3
    return ((r << 11) | (g << 5) | b).astype(">u2" if endianness == "big" else "<u2").tobytes()


def bgr(image):
    return np.take(np.asarray(image), (2, 1, 0), axis=-1).tobytes()


def bgra(image):
    return np.take(np.asarray(image.convert("RGBA")), (2, 1, 0, 3), axis=-1).tobytes()


def chunked(data, n):
    for i in range(0, len(data), n):
        yield data[i: i + n]


# ---- lcd_comm_rev_b.py ----
def b_cmd(cmd, payload=()):
    payload = list(payload) + [0] * (8 - len(payload))
    return bytes([cmd] + payload + [cmd])


def b_draw(o, img, x, y):
    gw, gh = size((320, 480), o)
    w, h = img.size
    if o in (P, L):
        x0, y0, x1, y1 = x, y, x + w - 1, y + h - 1
    else:
        x0, y0 = gw - x - w, gh - y - h
        x1, y1 = gw - x - 1, gh - y - 1
    out = b_cmd(0xCC, [(x0 >> 8) & 255, x0 & 255, (y0 >> 8) & 255, y0 & 255,
                       (x1 >> 8) & 255, x1 & 255, (y1 >> 8) & 255, y1 & 255])
    if o in (RP, RL):
        img = img.rotate(180)
    return out + rgb565(img, "big")


def gen_b():
    case("b_open", b_cmd(0xCA, b"HELLO") + b_cmd(0xCB, [0]))
    for name, o in ORIENTS.items():
        f = frame(*size((320, 480), o))
        case(f"b_rect_{name}", b_draw(o, region(f, RECT_A), *RECT_A[:2]))
        case(f"b_full_{name}", b_draw(o, f, 0, 0))
    case("b_brightness_range", b_cmd(0xCE, [int((50 / 100) * 255)]))
    # set_power: upstream ScreenOff = SetBrightness(0), ScreenOn = SetBrightness(level) (the app re-applies it)
    case("b_power_off", b_cmd(0xCE, [int((0 / 100) * 255)]))
    case("b_power_on", b"")
    case("b_brightness_onoff", b_cmd(0xCE, [1 if 0 == 0 else 0]) + b_cmd(0xCE, [0]))


# ---- lcd_comm_rev_c.py ----
C_MODELS = {"2": ((480, 480), bytes((0x0E, 0x10))), "5": ((480, 800), bytes((0x17, 0x70))),
            "8.8": ((480, 1920), bytes((0x38, 0x40)))}
EF69 = bytes((0xef, 0x69, 0x00, 0x00, 0x00, 0x01))


def c_send(cmd: bytes, payload: bytes = b"", padding: bytes = b"\x00"):
    message = bytearray(cmd) + bytearray(payload)
    if not (len(message) / 250).is_integer():
        message += padding * (250 * ceil(len(message) / 250) - len(message))
    return bytes(message)


def c_full(model, o, image, dw):
    if model == "8.8":
        image = {L: lambda: image.rotate(270, expand=True), RL: lambda: image.rotate(90, expand=True),
                 P: lambda: image.rotate(180, expand=True), RP: lambda: image}[o]()
    else:
        image = {P: lambda: image.rotate(90, expand=True), RP: lambda: image.rotate(270, expand=True),
                 RL: lambda: image.rotate(180), L: lambda: image}[o]()
    out = c_send(bytes((0x86,)) + EF69)
    out += c_send(bytes((0x2c,)), padding=b"\x2c")
    out += c_send(bytes((0xc8, 0xef, 0x69, 0x00)) + C_MODELS[model][1], int(dw * dw / 64).to_bytes(2, "big"))
    out += c_send(b"", b"\x00".join(chunked(bgra(image), 249)))
    return out + c_send(bytes((0xcf,)) + EF69)


def c_update(model, o, image, x, y, count, rom):
    dw, dh = C_MODELS[model][0]
    gw, gh = size((dw, dh), o)
    x0, y0 = x, y
    if model == "8.8":
        if o == L:
            image = image.rotate(270, expand=True); y0 = gh - y - image.width
        elif o == RL:
            image = image.rotate(90, expand=True); x0 = gw - x - image.height
        elif o == P:
            image = image.rotate(180, expand=True); x0 = gh - y - image.height
            y0 = gw - x - image.width  # upstream: get_height() (offset bug); PanelForge uses the width
        else:
            x0, y0 = y, x
    else:
        if o == P:
            image = image.rotate(90, expand=True); x0 = gw - x - image.height
        elif o == RP:
            image = image.rotate(270, expand=True); y0 = gh - y - image.width
        elif o == RL:
            image = image.rotate(180); y0 = gw - x - image.width; x0 = gh - y - image.height
        else:
            x0, y0 = y, x
    if model != "2" and rom > 88:
        data, px = bgra(image), 4
    else:
        data, px = bgr(image), 3
    raw = bytearray()
    for h, line in enumerate(chunked(data, image.width * px)):
        raw += int(((x0 + h) * (dw if model == "8.8" else dh)) + y0).to_bytes(3, "big")
        raw += int(image.width).to_bytes(2, "big")
        raw += line
    payload = bytearray((0xcc, 0xef, 0x69, 0x00)) + int(len(raw) + 2).to_bytes(3, "big") + b"\x00" * 3 + count.to_bytes(4, "big")
    if len(raw) > 250:
        raw = bytearray(b"\x00").join(chunked(bytes(raw), 249))
    raw += b"\xef\x69"
    return c_send(b"", payload) + c_send(b"", raw) + c_send(bytes((0xcf,)) + EF69)


def gen_c():
    case("c_open", c_send(bytes((0x01, 0xef, 0x69, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0xc5, 0xd3)))
         + c_send(bytes((0x79,)) + EF69) + c_send(bytes((0x96,)) + EF69)
         + c_send(bytes((0x7d, 0xef, 0x69, 0x00, 0x00, 0x00, 0x05, 0x00, 0x00, 0x00, 0x2d)), bytes(4)))
    for model in C_MODELS:
        for rom in (87, 89):
            for name, o in ORIENTS.items():
                f = frame(*size(C_MODELS[model][0], o))
                s = c_update(model, o, region(f, RECT_A), *RECT_A[:2], 0, rom)
                s += c_update(model, o, region(f, RECT_B), *RECT_B[:2], 1, rom)
                case(f"c{model}_rom{rom}_rects_{name}", s)
        for name, o in ORIENTS.items():
            case(f"c{model}_full_{name}", c_full(model, o, frame(*size(C_MODELS[model][0], o)), 480))
    # ScreenOff = brightness 0 (as rev A) + STOP_VIDEO, STOP_MEDIA, TURNOFF; ScreenOn = STOP_VIDEO, STOP_MEDIA
    on = c_send(bytes((0x79,)) + EF69) + c_send(bytes((0x96,)) + EF69)
    case("c_power_off", c_send(bytes((0x7b, 0xef, 0x69, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00)), bytes((0,)))
         + on + c_send(bytes((0x83, 0xef, 0x69, 0x00, 0x00, 0x00, 0x01))))
    case("c_power_on", on)
    case("c_brightness", c_send(bytes((0x7b, 0xef, 0x69, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00)), bytes((int(50 / 100 * 255),))))


# ---- lcd_comm_rev_d.py ----
def d_draw(o, image, x, y):
    w, h = image.size
    if o in (P, RP):
        x0, y0, x1, y1 = x, y, x + w - 1, y + h - 1
    else:
        image = image.rotate(270, expand=True)
        x0, y0 = 320 - y - h, x
        x1, y1 = 320 - y - 1, x + w - 1
    out = bytes((67, 65)) + b"".join(v.to_bytes(2, "big") for v in (x0, x1, y0, y1))
    out += bytes((68, 0, 0, 0))
    out += b"".join(b"\x50" + c for c in chunked(rgb565(image, "big"), 63))
    return out + bytes((65, 0, 0, 0))


def gen_d():
    for name, o in ORIENTS.items():
        case(f"d_open_{name}", bytes((67, 71, 0, 0)) if o in (RP, RL) else bytes((67, 72, 0, 0)))
        case(f"d_rect_{name}", d_draw(o, region(frame(*size((320, 480), o)), RECT_A), *RECT_A[:2]))
    lv = (50 * 5).to_bytes(2, "big")
    case("d_power_off", bytes((67, 67)) + (0).to_bytes(2, "big") + bytes((67, 67)) + (0).to_bytes(2, "big"))
    case("d_power_on", b"")
    case("d_brightness", bytes((67, 67)) + lv + bytes((67, 67)) + lv)


# ---- lcd_comm_weact_a.py / lcd_comm_weact_b.py ----
def weact_draw(native, o, image, x, y):
    gw = size(native, o)[0]
    w, h = image.size
    x0, y0, x1, y1 = x, y, x + w - 1, y + h - 1
    b = bytes([0x05, x0 & 0xFF, x0 >> 8 & 0xFF, y0 & 0xFF, y0 >> 8 & 0xFF,
               x1 & 0xFF, x1 >> 8 & 0xFF, y1 & 0xFF, y1 >> 8 & 0xFF, 0x0A])
    return b + b"".join(chunked(rgb565(image, "little"), gw * 4))


def gen_weact():
    for model, native in (("a", (320, 480)), ("b", (80, 160))):
        for name, o in ORIENTS.items():
            case(f"weact{model}_open_{name}", bytes((0x42 | 0x80, 0x0A)) + bytes((0x02, o, 0x0A)))
            case(f"weact{model}_rect_{name}", weact_draw(native, o, region(frame(*size(native, o)), RECT_A), *RECT_A[:2]))
    off = bytes((0x03, 0, 1000 & 0xFF, 1000 >> 8 & 0xFF, 0x0A))
    case("weacta_power_off", off + bytes((0x06, 0, 0, 0x0A)) + bytes((0x07, 0x0A)))  # SetSensorReportTime(0), Free()
    case("weactb_power_off", off + bytes((0x07, 0x0A)))
    case("weact_power_on", b"")
    case("weact_brightness", bytes((0x03, int(50 / 100 * 255), 1000 & 0xFF, 1000 >> 8 & 0xFF, 0x0A)))


# ---- lcd_comm_turing_usb.py ----
MS = 12345678


def des_cbc(data: bytes) -> bytes:
    openssl = shutil.which("openssl") or r"C:\Program Files\Git\mingw64\bin\openssl.exe"
    key = b"slv3tuzx".hex()
    padded = data.ljust((len(data) + 7) // 8 * 8, b"\x00")
    return subprocess.run([openssl, "enc", "-des-cbc", "-K", key, "-iv", key, "-nopad",
                           "-provider", "legacy", "-provider", "default"],
                          input=padded, capture_output=True, check=True).stdout


def usb_header(a0: int, args=b"") -> bytes:
    packet = bytearray(500)
    packet[0] = a0
    packet[2] = 0x1A
    packet[3] = 0x6D
    packet[4:8] = MS.to_bytes(4, "little")
    packet[8:8 + len(args)] = args
    final = bytearray(512)
    enc = des_cbc(bytes(packet))
    final[:len(enc)] = enc
    final[510] = 161
    final[511] = 26
    return bytes(final)


def gen_usb():
    case("usb_sync", usb_header(10))
    case("usb_brightness", usb_header(14, bytes((int(50 / 100 * 102),))))
    # ScreenOff = Clear() (blank transparent PNG, upstream's is 480x1920) + SetBrightness(0); ScreenOn = brightness only
    case("usb_power_off_brightness", usb_header(14, bytes((int(0 / 100 * 102),))))
    case("usb_clear_pixels", bytes(480 * 1920 * 4))
    native = (480, 1920)  # 8.8" v1.x
    for name, o in ORIENTS.items():
        # screen state after the open (transparent black) + RECT_A pasted, rotated like upstream
        state = Image.new("RGBA", size(native, o), (0, 0, 0, 0))
        state.paste(region(frame(*size(native, o)), RECT_A), RECT_A[:2])
        t = {L: Image.Transpose.ROTATE_270, RL: Image.Transpose.ROTATE_90, P: Image.Transpose.ROTATE_180}.get(o)
        base = state.transpose(t) if t is not None else state
        case(f"usb_pixels_{name}", base.tobytes())  # compared with the decoded PNG the driver sends


gen_b(); gen_c(); gen_d(); gen_weact(); gen_usb()
with open(OUT, "w", newline="\n") as fh:
    fh.write("\n".join(cases) + "\n")
print(f"{len(cases)} cases -> {OUT}")
