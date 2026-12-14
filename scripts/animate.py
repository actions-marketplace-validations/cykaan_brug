"""Draw Brug's comment animation.

Brug, a bald brute with a wooden club, walks along a line of villagers, one per problem found
(at most five). He bonks each on the head; the villager collapses and drops a gold coin. At the
end the coins roll back to Brug and turn into a pouch in his hand.

Every figure is character art: its shapes are sampled on a fine grid of small character cells,
and each cell gets a character and a colour from how light that spot is, lit from the top left
and darker towards the bottom and the edges, like shaded ASCII art.

Writes assets/brug-<n>.gif (transparent, for light and dark pages) and a plain-text last frame,
assets/brug-<n>.txt, for n = 0..5.

Run: python3 scripts/animate.py   (needs Pillow and DejaVu Sans Mono)
"""

import io
import math
import struct

import numpy as np
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont

MONO = "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf"
ART_FONT = ImageFont.truetype("/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Bold.ttf", 9)
TEXT_FONT = ImageFont.truetype(MONO, 15)
BIG_FONT = ImageFont.truetype("/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Bold.ttf", 18)
CELL_W, CELL_H = 5, 7          # one art character
WIDTH, HEIGHT = 1080, 250
GROUND_Y = 215                  # pixel row of the ground line
KEY = (1, 2, 3)                 # transparent background
RAMP = ":+=x#%●"                # light to dark
LEVELS = len(RAMP)

BASE = {
    "skin": (226, 150, 105),
    "vskin": (238, 190, 150),
    "pants": (110, 80, 50),
    "shirt0": (70, 120, 200),
    "shirt1": (190, 65, 60),
    "shirt2": (70, 150, 80),
    "shirt3": (140, 85, 175),
    "shirt4": (215, 125, 40),
    "metal": (135, 140, 152),
    "hat": (214, 176, 90),
    "club": (150, 95, 45),
    "gold": (236, 180, 20),
    "dark": (60, 40, 35),
    "white": (215, 215, 215),
    "iris": (60, 110, 200),
}
FLAT = {"text": (139, 148, 158), "line": (139, 148, 158), "bonk": (220, 70, 60), "star": (240, 190, 40)}


def shade_colour(name, level):
    r, g, b = BASE[name]
    k = 1.3 - 0.7 * level / (LEVELS - 1)
    return (min(255, int(r * k)), min(255, int(g * k)), min(255, int(b * k)))


PALETTE = [KEY] + [shade_colour(n, lv) for n in BASE for lv in range(LEVELS)] + list(FLAT.values())


# Shapes, in pixels: ("ellipse", cx, cy, rx, ry), ("poly", [(x, y), ...]), ("rect", x0, y0, x1, y1).
def inside(shape, x, y):
    kind = shape[0]
    if kind == "ellipse":
        _, cx, cy, rx, ry = shape
        return ((x - cx) / rx) ** 2 + ((y - cy) / ry) ** 2 <= 1
    if kind == "rect":
        _, x0, y0, x1, y1 = shape
        return x0 <= x <= x1 and y0 <= y <= y1
    pts = shape[1]
    hit = False
    j = len(pts) - 1
    for i in range(len(pts)):
        xi, yi = pts[i]
        xj, yj = pts[j]
        if (yi > y) != (yj > y) and x < (xj - xi) * (y - yi) / (yj - yi) + xi:
            hit = not hit
        j = i
    return hit


def bbox(shape):
    kind = shape[0]
    if kind == "ellipse":
        _, cx, cy, rx, ry = shape
        return cx - rx, cy - ry, cx + rx, cy + ry
    if kind == "rect":
        return shape[1:]
    xs = [p[0] for p in shape[1]]
    ys = [p[1] for p in shape[1]]
    return min(xs), min(ys), max(xs), max(ys)


def transform(shape, fn):
    """Apply a point function to a shape; ellipses and rects become polygons."""
    if shape[0] == "poly":
        return ("poly", [fn(x, y) for x, y in shape[1]])
    if shape[0] == "rect":
        _, x0, y0, x1, y1 = shape
        return ("poly", [fn(x0, y0), fn(x1, y0), fn(x1, y1), fn(x0, y1)])
    _, cx, cy, rx, ry = shape
    return ("poly", [fn(cx + rx * math.cos(a), cy + ry * math.sin(a)) for a in [i * math.pi / 12 for i in range(24)]])


def thick_line(x0, y0, x1, y1, w0, w1):
    dx, dy = x1 - x0, y1 - y0
    n = math.hypot(dx, dy) or 1
    px, py = -dy / n, dx / n
    return ("poly", [(x0 + px * w0, y0 + py * w0), (x1 + px * w1, y1 + py * w1),
                     (x1 - px * w1, y1 - py * w1), (x0 - px * w0, y0 - py * w0)])


class Canvas:
    def __init__(self):
        self.cols = WIDTH // CELL_W
        self.rows = HEIGHT // CELL_H
        self.cells = {}  # (col, row) -> (char, colour)
        self.texts = []  # (x, y, text, colour, font)

    def part(self, shape, colour, ox=0, oy=0):
        """Fill a shape with shaded characters; ox, oy move it on the canvas."""
        x0, y0, x1, y1 = bbox(shape)
        x0, x1, y0, y1 = x0 + ox, x1 + ox, y0 + oy, y1 + oy
        cx, w = (x0 + x1) / 2, max(1.0, (x1 - x0) / 2)
        h = max(1.0, y1 - y0)
        for row in range(max(0, int(y0 // CELL_H)), min(self.rows, int(y1 // CELL_H) + 1)):
            for col in range(max(0, int(x0 // CELL_W)), min(self.cols, int(x1 // CELL_W) + 1)):
                x, y = col * CELL_W + CELL_W / 2, row * CELL_H + CELL_H / 2
                if not inside(shape, x - ox, y - oy):
                    continue
                v = (y - y0) / h                      # 0 at the top, 1 at the bottom
                e = ((x - cx) / w) ** 2               # 0 in the middle, 1 at the edges
                left = max(0.0, (cx - x) / w) * 0.15  # light comes from the top left
                grain = 0.0
                s = 0.10 + 0.55 * v + 0.35 * e - left + grain
                level = max(0, min(LEVELS - 1, int(s * LEVELS)))
                self.cells[(col, row)] = (RAMP[level], shade_colour(colour, level))

    def blob(self, shape, char, colour, ox=0, oy=0):
        """Fill a shape with one character in one colour (no shading)."""
        x0, y0, x1, y1 = bbox(shape)
        for row in range(max(0, int((y0 + oy) // CELL_H)), min(self.rows, int((y1 + oy) // CELL_H) + 1)):
            for col in range(max(0, int((x0 + ox) // CELL_W)), min(self.cols, int((x1 + ox) // CELL_W) + 1)):
                if inside(shape, col * CELL_W + CELL_W / 2 - ox, row * CELL_H + CELL_H / 2 - oy):
                    self.cells[(col, row)] = (char, colour)

    def eye(self, shape, pupil, ox, oy):
        """A cartoon eye: white inside, a ring of black dots around it, a black pupil."""
        x0, y0, x1, y1 = bbox(shape)
        hits = set()
        for row in range(max(0, int((y0 + oy) // CELL_H)), min(self.rows, int((y1 + oy) // CELL_H) + 1)):
            for col in range(max(0, int((x0 + ox) // CELL_W)), min(self.cols, int((x1 + ox) // CELL_W) + 1)):
                if inside(shape, col * CELL_W + CELL_W / 2 - ox, row * CELL_H + CELL_H / 2 - oy):
                    hits.add((col, row))
        black = shade_colour("dark", LEVELS - 1)
        for col, row in hits:
            edge = any((col + dc, row + dr) not in hits for dc, dr in ((1, 0), (-1, 0), (0, 1), (0, -1)))
            self.cells[(col, row)] = ("•", black) if edge else ("●", BASE["white"])
        self.blob(pupil, "●", black, ox, oy)
        px = (bbox(pupil)[0] + bbox(pupil)[2]) / 2 + ox
        py = (bbox(pupil)[1] + bbox(pupil)[3]) / 2 + oy
        self.cells[(int(px // CELL_W), int(py // CELL_H))] = ("●", black)

    def mark(self, x, y, char, colour):
        col, row = int(x // CELL_W), int(y // CELL_H)
        self.cells[(col, row)] = (char, colour if isinstance(colour, tuple) else shade_colour(colour, LEVELS - 1))

    def text(self, x, y, text, colour, font=TEXT_FONT):
        self.texts.append((x, y, text, FLAT[colour], font))

    def image(self, bg=KEY):
        img = Image.new("RGB", (WIDTH, HEIGHT), bg)
        d = ImageDraw.Draw(img)
        d.fontmode = "1"
        for (col, row), (ch, colour) in self.cells.items():
            d.text((col * CELL_W, row * CELL_H - 1), ch, font=ART_FONT, fill=colour)
        for x, y, t, colour, font in self.texts:
            d.text((x, y), t, font=font, fill=colour)
        return img


# ---- figures (pixels, origin at the feet, negative y is up) ----

def brug(c, x, pose="stand", club="carry", step=0):
    g = GROUND_Y
    stride = 8 if step % 2 else -8
    # Bare legs and feet, and nothing on but brown underpants.
    c.part(thick_line(-11, -62, -11 - stride, -4, 9, 8), "skin", x, g)
    c.part(thick_line(11, -62, 11 + stride, -4, 9, 8), "skin", x, g)
    c.part(("rect", -21 - stride, -6, -4 - stride, 0), "skin", x, g)
    c.part(("rect", 4 + stride, -6, 21 + stride, 0), "skin", x, g)
    c.part(("poly", [(-25, -74), (25, -74), (24, -58), (4, -48), (-4, -48), (-24, -58)]), "pants", x, g)
    # Bare torso, shoulders wider than the hips.
    c.part(("poly", [(-34, -140), (34, -140), (25, -70), (-25, -70)]), "skin", x, g)
    c.part(("rect", -7, -152, 7, -138), "skin", x, g)
    # Left arm hangs down.
    c.part(thick_line(-34, -136, -44, -80, 9, 7), "skin", x, g)
    # Right arm: down, raised or swung, holding the club.
    hand = {"carry": (40, -82), "raise": (44, -186), "hit": (78, -128), "pouch": (42, -84)}[club]
    c.part(thick_line(34, -136, hand[0], hand[1], 9, 7), "skin", x, g)
    if club == "carry":
        c.part(thick_line(hand[0], hand[1], hand[0] + 22, hand[1] - 75, 3, 8), "club", x, g)
    elif club == "raise":
        c.part(thick_line(hand[0], hand[1], hand[0] - 26, hand[1] - 34, 3, 9), "club", x, g)
    elif club == "hit":
        c.part(thick_line(hand[0], hand[1], hand[0] + 78, hand[1] - 6, 3, 9), "club", x, g)
    elif club == "pouch":
        c.part(("ellipse", hand[0] + 6, hand[1] + 10, 11, 12), "gold", x, g)
        c.part(("rect", hand[0] + 2, hand[1] - 6, hand[0] + 10, hand[1] - 1), "pants", x, g)
    # Bald head, ears, face.
    c.part(("ellipse", -24, -178, 5, 8), "skin", x, g)
    c.part(("ellipse", 24, -178, 5, 8), "skin", x, g)
    c.part(("ellipse", 0, -180, 24, 30), "skin", x, g)
    if pose == "happy":
        c.mark(x - 10, g - 181, "^", shade_colour("iris", LEVELS - 1))
        c.mark(x + 10, g - 181, "^", shade_colour("iris", LEVELS - 1))
        c.mark(x - 5, g - 165, "\\", "dark")
        c.mark(x, g - 163, "_", "dark")
        c.mark(x + 5, g - 165, "/", "dark")
    else:
        # Eyes: white either side of a blue iris with its pupil.
        for ex in (-10, 10):
            c.mark(x + ex - 5, g - 181, "●", BASE["white"])
            c.mark(x + ex, g - 181, "◉", shade_colour("iris", LEVELS - 1))
            c.mark(x + ex + 5, g - 181, "●", BASE["white"])
        mouth = "o" if pose == "swing" else "▬"
        for mx in (-4, 0, 4):
            c.mark(x + mx, g - 164, mouth, "dark")


HAT = ("poly", [(-20, -132), (20, -132), (0, -158)])


def villager_shapes(with_hat, k=0):
    return [
        (("rect", -13, -48, -2, 0), "pants"),
        (("rect", 2, -48, 13, 0), "pants"),
        (("poly", [(-20, -100), (20, -100), (16, -46), (-16, -46)]), f"shirt{k % 5}"),
        (thick_line(-19, -96, -25, -58, 5, 4), f"shirt{k % 5}"),
        (thick_line(19, -96, 25, -58, 5, 4), f"shirt{k % 5}"),
        (("ellipse", 0, -118, 15, 18), "vskin"),
    ] + ([(HAT, "hat")] if with_hat else [])


def tool_shapes(k):
    """Each villager's farm tool, standing upright in his right hand (shapes, colour)."""
    wood, metal = "club", "metal"
    handle = (thick_line(28, -6, 31, -150, 3.5, 3.5), wood)
    kind = k % 5
    if kind == 0:  # scythe: a long curved blade at the top, sweeping back
        return [handle, (("poly", [(33, -156), (0, -152), (-26, -138), (-30, -130), (-4, -140), (31, -144)]), metal)]
    if kind == 1:  # pickaxe
        return [(thick_line(28, -6, 31, -126, 3.5, 3.5), wood),
                (("poly", [(0, -120), (31, -136), (62, -120), (56, -114), (31, -126), (6, -114)]), metal)]
    if kind == 2:  # pitchfork: three tines
        return [handle, (("rect", 17, -156, 45, -150), metal)] + [
            (("rect", tx - 2.5, -182, tx + 2.5, -152), metal) for tx in (19, 31, 43)]
    if kind == 3:  # shovel: a wide blade at the bottom, a grip on top
        return [(thick_line(28, -34, 31, -150, 3.5, 3.5), wood), (("rect", 22, -162, 40, -150), wood),
                (("poly", [(15, -36), (43, -36), (41, -8), (29, 0), (17, -8)]), metal)]
    # rake: a crossbar of teeth
    return [handle, (("rect", 9, -156, 53, -150), metal)] + [
        (("rect", tx - 2, -150, tx + 2, -138), metal) for tx in (11, 21, 31, 41, 51)]


def villager(c, x, state="stand", fear=0.0, k=0):
    """fear, 0 to 1, swells his eyes like an old cartoon as Brug closes in."""
    g = GROUND_Y
    if state in ("stand", "hit"):
        for shape, colour in tool_shapes(k):
            c.part(shape, colour, x, g)
        for shape, colour in villager_shapes(state == "stand", k):
            c.part(shape, colour, x, g)
        if state == "hit":
            c.mark(x - 6, g - 120, "x", "dark")
            c.mark(x + 6, g - 120, "x", "dark")
            c.mark(x, g - 108, "o", "dark")
        elif fear <= 0:
            c.mark(x - 6, g - 120, "●", "dark")
            c.mark(x + 6, g - 120, "●", "dark")
        else:
            # Side by side at eye level: the eyes swell and stretch out towards Brug, who comes
            # from the left; the near eye reaches furthest. The pupils stay fixed on him.
            ry = 8 + 4 * fear
            for cx, rx in ((-6 - 18 * fear, 6 + 12 * fear), (8 - 2 * fear, 6 + 3 * fear)):
                cy = -125
                px = cx - rx * 0.55
                c.eye(("ellipse", cx, cy, rx, ry), ("ellipse", px, cy, 1.5 + 2.5 * fear, 1.5 + 2.5 * fear), x, g)
            if fear >= 1:
                c.text(x - 4, g - 178, "!", "bonk", BIG_FONT)
    else:  # collapsed: squashed into a heap, eyes crossed
        squash = lambda px, py: (px * 1.25, py * 0.34)
        # The tool falls flat beside him: the handle along the ground, the head turned up.
        c.part(("rect", 26, -11, 26 + 75, -4), "club", x, g)
        lie = lambda px, py: (26 - py * 0.5, -8 - abs(px - 31) * 0.8)
        for shape, colour in tool_shapes(k):
            if colour == "metal":
                c.part(transform(shape, lie), colour, x, g)
        for shape, colour in villager_shapes(False, k):
            c.part(transform(shape, squash), colour, x, g)
        c.mark(x - 7, g - 40, "x", "dark")
        c.mark(x + 7, g - 40, "x", "dark")


def coin(c, x, y):
    c.part(("ellipse", 0, 0, 9, 9), "gold", x, y)


# ---- the story ----

V_START, V_STEP = 250, 170
HIT_GAP = 140  # Brug stands this far left of the villager he bonks


def scene(n, fallen, coins, caption, skip=None, fear=0.0):
    c = Canvas()
    c.text(0, GROUND_Y + 10, caption, "text")
    c.texts.append((0, GROUND_Y - 4, "_" * 216, FLAT["line"], ART_FONT))
    for k in range(n):
        if k != skip:
            villager(c, V_START + k * V_STEP, "down" if k < fallen else "stand", fear if k == fallen else 0.0, k)
    for cx in coins:
        coin(c, cx, GROUND_Y - 7)
    return c


def frames_for(n):
    out = []
    if n == 0:
        caption = "brug: nothing to bonk today"
        for pose, ms in (("stand", 1400), ("happy", 900)):
            c = scene(0, 0, [], caption)
            brug(c, 60, pose)
            out.append((c, ms))
        return out
    caption = f"brug: {n} problem{'s' if n != 1 else ''}, {n} bonk{'s' if n != 1 else ''}"
    x, coins = 60, []
    for k in range(n):
        vx = V_START + k * V_STEP
        target = vx - HIT_GAP
        step = 0
        while x < target:
            x = min(x + 24, target)
            fear = max(0.0, 1 - (target - x) / 120) * 0.8
            c = scene(n, k, coins, caption, fear=fear)
            brug(c, x, step=step + 1 if x < target else 0)
            out.append((c, 130))
            step += 1
        c = scene(n, k, coins, caption, fear=1.0)
        brug(c, x, club="raise")
        out.append((c, 260))
        # BONK: the hat flies off.
        c = scene(n, k, coins, caption, skip=k)
        villager(c, vx, "hit", k=k)
        c.part(HAT, "hat", vx + 22, GROUND_Y - 38)
        brug(c, x, pose="swing", club="hit")
        c.text(vx - 80, 4, "BONK!", "bonk", BIG_FONT)
        out.append((c, 330))
        # He collapses with stars; a coin pops out and lands beside him.
        path = [(vx + 6, GROUND_Y - 150), (vx + 22, GROUND_Y - 118), (vx + 36, GROUND_Y - 60), (vx + 44, GROUND_Y - 7)]
        for i, (px, py) in enumerate(path):
            c = scene(n, k + 1, coins, caption)
            brug(c, x)
            coin(c, px, py)
            if i < 3:
                c.text(vx - 22, GROUND_Y - 72, "* * *", "star")
            out.append((c, 110))
        coins.append(vx + 44)
    # The coins roll back to Brug and become a pouch.
    while coins:
        coins = [cx - 70 for cx in coins if cx - 70 > x + 50]
        c = scene(n, n, coins, caption)
        brug(c, x)
        out.append((c, 100))
    c = scene(n, n, [], caption + f"   +{n} gold")
    brug(c, x, pose="happy", club="pouch")
    out.append((c, 2600))
    return out


def text_frame(n):
    if n == 0:
        return "brug: nothing to bonk today\n  (ò_ó)/#\n"
    return (f"brug: {n} problem{'s' if n != 1 else ''}, {n} bonk{'s' if n != 1 else ''}, +{n} gold\n"
            "  (^‿^)(●)   " + "  _(x_x)_" * n + "\n")


def lzw_block(img, clear):
    """The LZW data of a one-frame GIF as Pillow encodes it (code size and sub-blocks)."""
    buf = io.BytesIO()
    img.save(buf, "GIF", transparency=clear, optimize=False, interlace=False)
    data = buf.getvalue()
    pos = 13 + (3 << ((data[10] & 7) + 1) if data[10] & 0x80 else 0)
    while data[pos] == 0x21:  # skip extensions
        pos += 2
        while data[pos]:
            pos += data[pos] + 1
        pos += 1
    assert data[pos] == 0x2C and not data[pos + 9] & 0x80
    return data[pos + 10:-1]


def mask_box(mask):
    rows, cols = np.any(mask, axis=1), np.any(mask, axis=0)
    if not rows.any():
        return None
    y0, y1 = np.where(rows)[0][[0, -1]]
    x0, x1 = np.where(cols)[0][[0, -1]]
    return int(x0), int(y0), int(x1) + 1, int(y1) + 1


def save_gif(frames, path):
    """Write a transparent GIF that stays small. Each frame sends only the box that changed.
    Where something has to vanish (Brug walking on leaves empty ground behind), the frame
    before is told to clear its box once shown ("restore to background"), and that box is made
    large enough to cover what vanishes; the next frame then redraws whatever belongs there."""
    flat = [v for rgb in PALETTE for v in rgb] + list(KEY) * (256 - len(PALETTE))
    pal = Image.new("P", (1, 1))
    pal.putpalette(flat)
    t = 0  # KEY is palette entry 0: the transparent index
    shots, durations = [], []
    for c, ms in frames:
        img = c.image().quantize(palette=pal, dither=Image.Dither.NONE)
        arr = np.where(np.array(img) >= len(PALETTE), t, np.array(img)).astype(np.uint8)
        if shots and np.array_equal(arr, shots[-1]):
            durations[-1] += ms  # the same picture again: show the last one longer
            continue
        shots.append(arr)
        durations.append(ms)
    shape = shots[0].shape
    out = bytearray(b"GIF89a" + struct.pack("<HHBBB", shape[1], shape[0], 0xF7, t, 0) + bytes(flat))
    out += b"\x21\xff\x0bNETSCAPE2.0\x03\x01\x00\x00\x00"  # loop forever
    plan = []  # [x0, y0, x1, y1, pixels, disposal, delay in ms]
    canvas = np.full(shape, t, np.uint8)
    for shot, ms in zip(shots, durations):
        vanish = (canvas != t) & (shot == t)
        if vanish.any():
            # A blink-short repeat of the picture on screen, over just the box that has to go
            # empty, which clears that box once shown. Nothing visible changes.
            x0, y0, x1, y1 = mask_box(vanish)
            plan[-1][6] = max(20, plan[-1][6] - 20)
            plan.append([x0, y0, x1, y1, np.full((y1 - y0, x1 - x0), t, np.uint8), 2, 20])
            canvas[y0:y1, x0:x1] = t
        x0, y0, x1, y1 = mask_box(canvas != shot) or (0, 0, 1, 1)
        part = shot[y0:y1, x0:x1].copy()
        part[part == canvas[y0:y1, x0:x1]] = t  # already on screen: send as transparent
        canvas[y0:y1, x0:x1] = np.where(part != t, part, canvas[y0:y1, x0:x1])
        assert np.array_equal(canvas, shot), "a frame would show wrongly"
        plan.append([x0, y0, x1, y1, part, 1, ms])
    for x0, y0, x1, y1, part, disposal, ms in plan:
        sub = Image.fromarray(part, "P")
        sub.putpalette(flat)
        out += b"\x21\xf9\x04" + struct.pack("<BHB", (disposal << 2) | 1, max(2, ms // 10), t) + b"\x00"
        out += b"\x2c" + struct.pack("<HHHHB", x0, y0, x1 - x0, y1 - y0, 0) + lzw_block(sub, t)
    out += b"\x3b"
    Path(path).write_bytes(bytes(out))


def main():
    assets = Path(__file__).resolve().parent.parent / "assets"
    assets.mkdir(exist_ok=True)
    for n in range(6):
        frames = frames_for(n)
        save_gif(frames, assets / f"brug-{n}.gif")
        (assets / f"brug-{n}.txt").write_text(text_frame(n))
        print(n, len(frames), "frames")


if __name__ == "__main__":
    main()
