"""Draw Brug's comment animation, a small strip in the spirit of a review bot's mascot line.

Brug, a little bald brute with a wooden club, walks along a line of villagers, one per problem
found (at most five). He bonks each on the head; the villager faints and drops a gold coin. At
the end the coins roll back to Brug and turn into a pouch in his hand.

Writes assets/brug-<n>.gif (transparent background, so it suits light and dark pages) and the
last frame as text, assets/brug-<n>.txt, for n = 0..5.

Run: python3 scripts/animate.py   (needs Pillow and DejaVu Sans Mono)
"""

from pathlib import Path
from PIL import Image, ImageDraw, ImageFont

COLS, ROWS = 116, 10
GROUND = 8  # the caption sits under the ground line
FONT = ImageFont.truetype("/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf", 15)
CW, CH = 9, 18
PAD = 6
KEY = (1, 2, 3)  # the transparent background
C = {
    "brug": (170, 100, 60),   # Brug's outline
    "skin": (235, 180, 140),  # the dots that fill bodies
    "spot": (200, 60, 60),
    "club": (140, 90, 45),
    "vill": (70, 120, 200),
    "gold": (224, 168, 0),
    "text": (139, 148, 158),
    "bonk": (220, 70, 60),
    "line": (139, 148, 158),
}

# Brug, eight rows tall: double-lined arms and legs, a body filled with skin-coloured dots,
# and ".:." spots on his bald crown.
TORSO = ["  /|...|\\  ", " //|...|\\\\ ", "   |...|   "]
BRUG = {
    "stand": ["    .:.    ", "   (ò_ó)   "] + TORSO + ["   |.|.|   ", "   |.|.|   ", "   '-''-'  "],
    "walk": ["    .:.    ", "   (ò_ó)   "] + TORSO + ["   /./|.|  ", "  /./ |.|  ", "  '-' '-'  "],
    "swing": ["    .:.    ", "   (ò ó)   "] + TORSO + ["   |.|.|   ", "   |.|.|   ", "   '-''-'  "],
    "happy": ["    .:.    ", "   (^‿^)   "] + TORSO + ["   |.|.|   ", "   |.|.|   ", "   '-''-'  "],
}
VILLAGER = ["  _^_  ", " (o.o) ", " /|.|\\ ", "/ |.| \\", " |.|.| ", " |_|_| "]
VILLAGER_HIT = ["       ", " (x_x) "] + VILLAGER[2:]
VILLAGER_DOWN = "(x_x)=:=<"
V_START, V_STEP = 15, 22
BRUG_GAP = 13  # Brug stands this many columns left of the villager he bonks


def dots(f, row, col, text, line_colour, dot_colour):
    """Put text, drawing its dots in the body colour."""
    for i, ch in enumerate(text):
        if ch != " ":
            f.put(row, col + i, ch, dot_colour if ch in ".:" else line_colour)


class Frame:
    def __init__(self):
        self.cells = [[(" ", None)] * COLS for _ in range(ROWS)]

    def put(self, row, col, text, colour):
        line = self.cells[row] = list(self.cells[row])
        for i, ch in enumerate(text):
            if ch != " " and 0 <= col + i < COLS:
                line[col + i] = (ch, colour)

    def text(self):
        return "\n".join("".join(ch for ch, _ in row).rstrip() for row in self.cells)

    def image(self):
        img = Image.new("RGB", (COLS * CW + 2 * PAD, ROWS * CH + 2 * PAD), KEY)
        d = ImageDraw.Draw(img)
        d.fontmode = "1"  # no anti-aliasing, so the transparent edge stays clean
        for r, row in enumerate(self.cells):
            for c, (ch, colour) in enumerate(row):
                if ch != " ":
                    d.text((PAD + c * CW, PAD + r * CH), ch, font=FONT, fill=C[colour])
        return img


def brug(f, col, pose, club=None):
    for r, line in enumerate(BRUG[pose]):
        dots(f, r, col, line, "brug", "skin")
    f.put(0, col + 4, ".:.", "spot")
    f.put(1, col + 4, "ò ó" if pose in ("stand", "walk", "swing") else "^ ^", "brug")
    f.put(1, col + 5, "_" if pose != "swing" else " ", "brug")
    if pose == "happy":
        f.put(1, col + 5, "‿", "brug")
    if club == "carry":  # on the shoulder, held in the right hand
        f.put(1, col + 11, "#", "club")
        f.put(2, col + 10, "/", "club")
    elif club == "raise":
        f.put(0, col + 11, "##", "club")
        f.put(1, col + 11, "/", "club")
        f.put(2, col + 10, "/", "club")
    elif club == "hit":  # swung out level with a villager's head
        f.put(3, col + 11, "==#", "club")
    elif club == "pouch":
        f.put(2, col + 11, "^", "gold")
        f.put(3, col + 10, "(●)", "gold")


def scene(n, bonked, coins, caption):
    """The ground, the caption, fallen villagers, standing villagers and coins on the ground."""
    f = Frame()
    f.put(GROUND, 0, "─" * COLS, "line")
    f.put(GROUND + 1, 0, caption, "text")
    for k in range(n):
        v = V_START + k * V_STEP
        if k < bonked:
            dots(f, GROUND - 1, v, VILLAGER_DOWN, "vill", "skin")
        else:
            for r, line in enumerate(VILLAGER):
                dots(f, GROUND - len(VILLAGER) + r, v, line, "vill", "skin")
    for c in coins:
        f.put(GROUND - 1, c, "o", "gold")
    return f


def frames_for(n):
    out = []
    if n == 0:
        caption = "brug: nothing to bonk today"
        for pose, ms in (("stand", 1200), ("happy", 900)):
            f = scene(0, 0, [], caption)
            brug(f, 3, pose, "carry")
            out.append((f, ms))
        return out
    caption = f"brug: {n} problem{'s' if n != 1 else ''}, {n} bonk{'s' if n != 1 else ''}"
    col, coins = 1, []
    for k in range(n):
        v = V_START + k * V_STEP
        target = v - BRUG_GAP
        # Walk up to the next villager.
        step = 0
        while col < target:
            col = min(col + 2, target)
            f = scene(n, k, coins, caption)
            brug(f, col, "walk" if step % 2 else "stand", "carry")
            out.append((f, 90))
            step += 1
        # Raise the club.
        f = scene(n, k, coins, caption)
        brug(f, col, "stand", "raise")
        out.append((f, 260))
        # Bonk: the hat flies off.
        top = GROUND - len(VILLAGER)
        f = scene(n, k, coins, caption)
        for r in range(len(VILLAGER)):
            f.cells[top + r] = [(" ", None) if v <= i < v + 7 else cell for i, cell in enumerate(f.cells[top + r])]
        for r, line in enumerate(VILLAGER_HIT):
            dots(f, top + r, v, line, "vill", "skin")
        f.put(0, v + 6, "_^_", "vill")
        brug(f, col, "swing", "hit")
        f.put(0, v - 3, "BONK!", "bonk")
        out.append((f, 320))
        # He faints; a coin pops out of his head and drops beside him.
        path = ((top, v + 3), (top + 1, v + 1), (GROUND - 3, v - 1), (GROUND - 1, v - 2))
        for coin_row, coin_col in path:
            f = scene(n, k + 1, coins, caption)
            brug(f, col, "stand", "carry")
            f.put(coin_row, coin_col, "o", "gold")
            if coin_row < GROUND - 1:
                f.put(GROUND - 2, v + 1, "* * *", "gold")
            out.append((f, 110))
        coins.append(v - 2)
    # The coins roll back to Brug and become a pouch.
    while coins:
        coins = [c + 4 for c in coins if c + 4 < col]
        f = scene(n, n, coins, caption)
        brug(f, col, "stand", "carry")
        out.append((f, 70))
    f = scene(n, n, [], caption + f"  +{n} gold")
    brug(f, col, "happy", "pouch")
    out.append((f, 2600))
    return out


def save_gif(frames, path):
    # A fixed palette: index 0 is the transparent background, then the drawing colours.
    pal = [KEY] + list(C.values())
    flat = [v for rgb in pal for v in rgb] + [0] * (768 - 3 * len(pal))
    p_img = Image.new("P", (1, 1))
    p_img.putpalette(flat)
    images = [f.image().quantize(palette=p_img, dither=Image.Dither.NONE) for f, _ in frames]
    images[0].save(
        path,
        save_all=True,
        append_images=images[1:],
        duration=[ms for _, ms in frames],
        loop=0,
        transparency=0,
        disposal=2,
        optimize=False,
    )


def main():
    assets = Path(__file__).resolve().parent.parent / "assets"
    assets.mkdir(exist_ok=True)
    for n in range(6):
        frames = frames_for(n)
        save_gif(frames, assets / f"brug-{n}.gif")
        (assets / f"brug-{n}.txt").write_text(frames[-1][0].text() + "\n")
        print(n, len(frames), "frames")


if __name__ == "__main__":
    main()
