"""Draw Brug's comment animation: for every problem found, Brug bonks one villager with his
wooden club, the villager faints and drops gold. Writes assets/brug-<n>.gif for n = 0..5 and
the last frame of each as text (assets/brug-<n>.txt) for comments that cannot show images.

Run: python3 scripts/animate.py   (needs Pillow and DejaVu Sans Mono)
"""

from pathlib import Path
from PIL import Image, ImageDraw, ImageFont

COLS, ROWS = 64, 17
GROUND = 15  # row of the ground line
FONT = ImageFont.truetype("/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf", 16)
CW, CH = 10, 19
BG = (13, 17, 23)
C = {
    "skin": (232, 184, 150),
    "spot": (200, 70, 70),
    "brow": (150, 110, 85),
    "pants": (140, 110, 70),
    "eye": (235, 240, 255),
    "club": (166, 98, 48),
    "hat": (200, 160, 100),
    "shirt": (91, 141, 214),
    "vskin": (240, 205, 170),
    "gold": (255, 210, 60),
    "text": (201, 209, 217),
    "bonk": (255, 123, 114),
    "star": (255, 230, 120),
    "ground": (70, 80, 90),
}

# Brug: (text, mask) rows. Mask letters pick a colour; an unmarked character is skin.
BRUG = [
    ("     _.----._     ", "                  "),
    ("   .' .:.:.  '.   ", "      rrrrr       "),
    ("  |  ~~~  ~~~  |  ", "     bbb  bbb     "),
    ("  |  (o)  (o)  |  ", "      e    e      "),
    ("  |     ,)     |  ", "                  "),
    ("  |   .____.   |  ", "                  "),
    ("   '.:::::::.'    ", "     bbbbbbb      "),
    (" ____|      |____ ", "                  "),
    ("/                \\", "                  "),
    ("|  |  .    .  |  |", "                  "),
    ("\\_|          |_/ ", "                  "),
    ("   |___||___|     ", "   pppppppppp     "),
    ("   |__|  |__|     ", "   pppp  pppp     "),
]
MASK = {"s": "skin", "r": "spot", "b": "brow", "e": "eye", "p": "pants", " ": None}

# The club, drawn from Brug's right hand.
CLUB_UP = ["    ##", "   ##", "  //", " //", "//"]          # raised over the shoulder
CLUB_SWING = ["           ==##", "       .=='", "   .=='", "=='"]  # swung up into a head
CLUB_DOWN = ["\\\\", "  ##"]                                   # resting on the ground

VILLAGER = [
    ("  _____ ", "  hhhhh "),
    (" /_____\\", " hhhhhhh"),
    ("  (o o) ", "  vvvvv "),
    ("  ( - ) ", "  vvvvv "),
    ("  /|=|\\ ", "  ttttt "),
    (" / |=| \\", " t ttt t"),
    ("   | |  ", "   t t  "),
    ("   / \\  ", "   t t  "),
]
VILLAGER_HIT = [VILLAGER[0], VILLAGER[1], ("  (x x) ", "  vvvvv "), ("  ( o ) ", "  vvvvv ")] + VILLAGER[4:]
VILLAGER_DOWN = [
    ("  _____       ", "  hhhhh       "),
    (" /_____\\(x_x)=|=|=<", " hhhhhhhvvvvvtttttt"),
]
VMASK = {"h": "hat", "v": "vskin", "t": "shirt", " ": None}


class Frame:
    def __init__(self):
        self.cells = [[(" ", None) for _ in range(COLS)] for _ in range(ROWS)]

    def put(self, row, col, text, colour):
        for i, ch in enumerate(text):
            c = col + i
            if ch != " " and 0 <= row < ROWS and 0 <= c < COLS:
                self.cells[row][c] = (ch, colour)

    def sprite(self, rows, top, left, mask_map, mask_default=None):
        for r, row in enumerate(rows):
            if isinstance(row, tuple):
                text, mask = row
                fill = next((k for k in mask_map if k != " "), None)
                for i, ch in enumerate(text):
                    m = mask[i] if i < len(mask) else " "
                    # An unmarked character takes the sprite's first colour.
                    colour = mask_map.get(m) or mask_map.get(fill) or mask_default
                    if ch != " " and colour:
                        self.put(top + r, left + i, ch, colour)
            else:
                self.put(top + r, left, row, mask_default)

    def text(self):
        return "\n".join("".join(ch for ch, _ in row).rstrip() for row in self.cells)

    def image(self):
        img = Image.new("RGB", (COLS * CW + 20, ROWS * CH + 16), BG)
        d = ImageDraw.Draw(img)
        for r, row in enumerate(self.cells):
            for c, (ch, colour) in enumerate(row):
                if ch != " ":
                    d.text((10 + c * CW, 8 + r * CH), ch, font=FONT, fill=C[colour])
        return img


BRUG_LEFT, BRUG_TOP = 2, GROUND - len(BRUG)
HAND_ROW, HAND_COL = BRUG_TOP + 10, BRUG_LEFT + 17
V_TOP = GROUND - len(VILLAGER)
V_HIT_COL = HAND_COL + 10  # the swung club's tip lands on this villager's head


def base(gold, caption, total):
    f = Frame()
    f.put(GROUND, 0, "_" * COLS, "ground")
    f.sprite(BRUG, BRUG_TOP, BRUG_LEFT, MASK)
    f.put(0, 1, caption, "text")
    if total:
        f.put(1, 1, f"gold: {'$' * gold}{' ' * (total - gold)}  {gold}/{total}", "gold")
    return f


def club(f, pose):
    if pose == "up":
        f.sprite(CLUB_UP, HAND_ROW - len(CLUB_UP) + 1, HAND_COL, {}, "club")
    elif pose == "swing":
        f.sprite(CLUB_SWING, HAND_ROW - len(CLUB_SWING) + 1, HAND_COL, {}, "club")
    else:
        f.sprite(CLUB_DOWN, HAND_ROW + 1, HAND_COL, {}, "club")


def frames_for(total):
    out = []  # (Frame, duration ms)
    if total == 0:
        caption = "brug: clean PR. Nobody gets bonked today."
        for blink in (False, False, True, False):
            f = base(0, caption, 0)
            club(f, "down")
            if blink:
                f.put(BRUG_TOP + 3, BRUG_LEFT + 5, "(-)  (-)", "eye")
            out.append((f, 900 if not blink else 150))
        return out
    shown = min(total, 5)
    caption = f"brug found {total} problem{'s' if total != 1 else ''}. One bonk each."
    gold = 0
    for n in range(shown):
        # The villager walks in from the right.
        for col in range(COLS - 9, V_HIT_COL - 1, -6):
            f = base(gold, caption, shown)
            club(f, "up")
            f.sprite(VILLAGER, V_TOP, col, VMASK)
            out.append((f, 90))
        # Wind up, then the bonk.
        f = base(gold, caption, shown)
        club(f, "up")
        f.sprite(VILLAGER, V_TOP, V_HIT_COL, VMASK)
        f.put(V_TOP - 2, V_HIT_COL + 1, "?", "text")
        out.append((f, 300))
        f = base(gold, caption, shown)
        club(f, "swing")
        f.sprite(VILLAGER_HIT, V_TOP, V_HIT_COL, VMASK)
        f.put(V_TOP - 2, V_HIT_COL - 1, "BONK!", "bonk")
        f.put(V_TOP - 1, V_HIT_COL + 1, "* . *", "star")
        out.append((f, 350))
        # He sways, then faints.
        f = base(gold, caption, shown)
        club(f, "down")
        f.sprite(VILLAGER_HIT, V_TOP, V_HIT_COL + 1, VMASK)
        f.put(V_TOP - 1, V_HIT_COL + 2, ". * .", "star")
        out.append((f, 200))
        # Down he goes, and a coin pops out.
        for step, (dr, dc) in enumerate([(-3, 3), (-5, 6), (-4, 9), (-1, 11)]):
            f = base(gold, caption, shown)
            club(f, "down")
            f.sprite(VILLAGER_DOWN, GROUND - 2, V_HIT_COL, VMASK)
            f.put(GROUND - 1 + dr, V_HIT_COL + 6 + dc, "$", "gold")
            if step == 0:
                f.put(GROUND - 4, V_HIT_COL + 8, "zzz", "text")
            out.append((f, 110))
        gold += 1
        f = base(gold, caption, shown)
        club(f, "down")
        f.sprite(VILLAGER_DOWN, GROUND - 2, V_HIT_COL, VMASK)
        f.put(GROUND - 4, V_HIT_COL + 8, "zzz", "text")
        f.put(GROUND - 1, V_HIT_COL + 17, "$", "gold")
        out.append((f, 500))
    last = base(gold, caption, shown)
    club(last, "down")
    last.sprite(VILLAGER_DOWN, GROUND - 2, V_HIT_COL, VMASK)
    last.put(GROUND - 4, V_HIT_COL + 8, "zzz", "text")
    if total > shown:
        last.put(2, 1, f"(+{total - shown} more, Brug's arm is tired)", "text")
    out.append((last, 2500))
    return out


def main():
    assets = Path(__file__).resolve().parent.parent / "assets"
    assets.mkdir(exist_ok=True)
    for total in range(0, 6):
        frames = frames_for(total)
        images = [f.image() for f, _ in frames]
        durations = [d for _, d in frames]
        images[0].save(
            assets / f"brug-{total}.gif",
            save_all=True,
            append_images=images[1:],
            duration=durations,
            loop=0,
            optimize=False,
            disposal=2,
        )
        (assets / f"brug-{total}.txt").write_text(frames[-1][0].text() + "\n")
        print(total, len(images), "frames")


if __name__ == "__main__":
    main()
