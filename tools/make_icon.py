"""Draw the dashboard icon: a little e-paper recorder with a happy face and a REC dot.
  python tools/make_icon.py  ->  tools/assets/dashboard.ico (+ preview png)"""
from pathlib import Path

from PIL import Image, ImageDraw

S = 1024
OUT = Path(__file__).resolve().parent / "assets"
APP = Path(__file__).resolve().parents[1] / "app"


def draw() -> Image.Image:
    im = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    # soft shadow
    d.rounded_rectangle((150, 130, 890, 930), 150, fill=(40, 30, 60, 70))
    # body: warm mint device
    d.rounded_rectangle((120, 90, 860, 890), 150, fill=(126, 214, 189, 255), outline=(52, 120, 104, 255), width=26)
    # e-paper screen
    d.rounded_rectangle((215, 185, 765, 735), 70, fill=(246, 244, 236, 255), outline=(52, 120, 104, 255), width=18)
    ink = (45, 45, 55, 255)
    # eyes (closed happy arcs)
    d.arc((300, 340, 420, 450), 200, 340, fill=ink, width=30)
    d.arc((560, 340, 680, 450), 200, 340, fill=ink, width=30)
    # blush
    d.ellipse((270, 450, 350, 500), fill=(255, 160, 170, 200))
    d.ellipse((630, 450, 710, 500), fill=(255, 160, 170, 200))
    # smile
    d.arc((400, 420, 580, 560), 20, 160, fill=ink, width=30)
    # REC dot top-left of the screen
    d.ellipse((255, 225, 325, 295), fill=(232, 72, 85, 255))
    # button under the screen
    d.rounded_rectangle((430, 780, 550, 830), 25, fill=(52, 120, 104, 255))
    return im


def main():
    OUT.mkdir(exist_ok=True)
    im = draw()
    im.resize((256, 256), Image.LANCZOS).save(OUT / "dashboard_preview.png")
    strip = Image.new("RGBA", (256 + 64 + 48 + 32 + 40, 256), (255, 255, 255, 255))
    x = 0
    for n in (256, 64, 48, 32):
        strip.alpha_composite(im.resize((n, n), Image.LANCZOS), (x, 256 - n)); x += n + 10
    strip.save(OUT / "dashboard_sizes.png")
    im.resize((256, 256), Image.LANCZOS).save(
        OUT / "dashboard.ico", sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])
    print("wrote", OUT / "dashboard.ico")
    # the desktop app uses the same drawing
    icons = APP / "src-tauri" / "icons"
    icons.mkdir(parents=True, exist_ok=True)
    for name, n in (("32x32", 32), ("128x128", 128), ("128x128@2x", 256), ("icon", 512)):
        im.resize((n, n), Image.LANCZOS).save(icons / f"{name}.png")
    im.resize((256, 256), Image.LANCZOS).save(icons / "icon.ico", sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (256, 256)])
    im.save(icons / "icon.icns")
    im.resize((264, 264), Image.LANCZOS).save(APP / "ui" / "logo.png")
    print("wrote", icons)


if __name__ == "__main__":
    main()
