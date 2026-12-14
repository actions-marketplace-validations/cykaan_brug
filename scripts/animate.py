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

COLS, ROWS = 82, 6
GROUND = 4  # the caption sits under the ground line
FONT = ImageFont.truetype("/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf", 18)
CW, CH = 11, 22
PAD = 6
KEY = (1, 2, 3)  # the transparent background
C = {
    "brug": (196, 120, 80),
    "spot": (200, 60, 60),
    "club": (140, 90, 45),
    "vill": (70, 120, 200),
    "gold": (224, 168, 0),
    "text": (139, 148, 158),
    "bonk": (220, 70, 60),
    "line": (139, 148, 158),
}

# Brug, three rows tall. The head's ".:." is his bald, spotty crown.
BRUG = {
    "stand": [" .:. ", "(ò_ó)", "/| |\\"],
    "walk": [" .:. ", "(ò_ó)", "<| |>"],
    "swing": [" .:. ", "(ò ó)", "/| |\\"],
    "happy": [" .:. ", "(^‿^)", "/| |\\"],
}
VILLAGER = [" _^_ ", "(o.o)", " /|\\ "]
VILLAGER_HIT = ["     ", "(x_x)", " /|\\ "]
VILLAGER_DOWN = "_(x_x)_"
V_START, V_STEP = 16, 14
BRUG_GAP = 8  # Brug stands this many columns left of the villager he bonks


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
        f.put(1 + r, col, line, "brug")
    f.put(1, col + 1, ".:.", "spot")
    if club == "carry":
        f.put(1, col + 5, "#", "club")
        f.put(2, col + 5, "/", "club")
    elif club == "raise":
        f.put(0, col + 5, "##", "club")
        f.put(1, col + 5, "/", "club")
    elif club == "hit":
        f.put(2, col + 5, "==#", "club")
    elif club == "pouch":
        f.put(1, col + 6, "^", "gold")
        f.put(2, col + 5, "(●)", "gold")


def scene(n, bonked, coins, caption):
    """The ground, the caption, fallen villagers, standing villagers and coins on the ground."""
    f = Frame()
    f.put(GROUND, 0, "─" * COLS, "line")
    f.put(GROUND + 1, 0, caption, "text")
    for k in range(n):
        v = V_START + k * V_STEP
        if k < bonked:
            f.put(3, v - 1, VILLAGER_DOWN, "vill")
        else:
            for r, line in enumerate(VILLAGER):
                f.put(1 + r, v, line, "vill")
    for c in coins:
        f.put(3, c, "o", "gold")
    return f


def frames_for(n):
    out = []
    if n == 0:
        caption = "brug: nothing to bonk today"
        for pose, ms in (("stand", 1200), ("happy", 900)):
            f = scene(0, 0, [], caption)
            brug(f, 2, pose, "carry")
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
        f = scene(n, k + 1, coins, caption)
        f.put(3, v - 1, "       ", "vill")
        f.cells[3] = [(" ", None) if v - 1 <= i < v + 6 else cell for i, cell in enumerate(f.cells[3])]
        for r, line in enumerate(VILLAGER_HIT):
            f.put(1 + r, v, line, "vill")
        f.put(0, v + 4, "_^_", "vill")
        brug(f, col, "swing", "hit")
        f.put(0, v - 1, "BONK!", "bonk")
        out.append((f, 320))
        # He faints; a coin pops up and drops beside him.
        for coin_row, coin_col in ((0, v + 2), (1, v + 1), (2, v - 1), (3, v - 2)):
            f = scene(n, k + 1, coins, caption)
            brug(f, col, "stand", "carry")
            f.put(coin_row, coin_col, "o", "gold")
            if coin_row < 3:
                f.put(2, v + 1, "* *", "gold")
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
