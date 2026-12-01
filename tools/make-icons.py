"""Render SyncTa's raster icons from the logo geometry (same shapes as assets/*.svg).

Outputs (in assets/):
  syncta.ico            multi-size Windows icon (16-256 px), embedded into SyncTa.exe by build.rs
  syncta-256.png        app tile, 256 px
  social-preview.png    1280x640 GitHub social preview (set it in repo Settings -> Social preview)

Requires Pillow:  python tools/make-icons.py
"""
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

ASSETS = Path(__file__).resolve().parent.parent / "assets"

# Paper plane seen from behind (viewBox 0 0 256 256), drawn back to front.
PLANE = [
    ([(207.3, 66.8), (129.6, 126.3), (129.6, 205.2), (168.4, 167.6)], "#475569"),  # keel (stem of the T)
    ([(207.3, 66.8), (129.6, 126.3), (28.0, 101.2)], "#94A3B8"),                  # far wing
    ([(207.3, 66.8), (129.6, 126.3), (228.0, 126.1)], "#E2E8F0"),                 # near wing
]
TILE = "#1E293B"
SS = 4  # supersampling factor for smooth edges


def tile(size: int) -> Image.Image:
    """App tile: rounded square with the plane optically centred (same as syncta-tile.svg at 32 px and up).

    Tiny sizes (taskbar, Explorer details, context menu) get a larger plane and tighter corners so the
    keel (the stem of the T) stays visible.
    """
    small = size <= 24
    scale, radius = (0.98, 44) if small else (0.88, 60)
    big = size * SS
    img = Image.new("RGBA", (big, big), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    d.rounded_rectangle([0, 0, big - 1, big - 1], radius=round(big * radius / 256), fill=TILE)
    k = big / 256
    for pts, color in PLANE:
        d.polygon([((128 + (x - 128) * scale) * k, (128 + (y - 136) * scale) * k) for x, y in pts], fill=color)
    return img.resize((size, size), Image.LANCZOS)


def font(names: list[str], size: int) -> ImageFont.FreeTypeFont:
    for n in names:
        try:
            return ImageFont.truetype(n, size)
        except OSError:
            continue
    return ImageFont.load_default()


def social_preview() -> Image.Image:
    w, h = 1280, 640
    img = Image.new("RGB", (w, h), "#0F172A")
    t = tile(320)
    img.paste(t, (150, (h - 320) // 2), t)
    d = ImageDraw.Draw(img)
    title = font(["segoeuib.ttf", "Inter-Bold.ttf", "DejaVuSans-Bold.ttf"], 132)
    body = font(["segoeui.ttf", "Inter-Regular.ttf", "DejaVuSans.ttf"], 38)
    d.text((540, 196), "SyncTa", font=title, fill="#F1F5F9")
    d.text((546, 370), "Files and clipboard between Windows", font=body, fill="#94A3B8")
    d.text((546, 420), "and iPhone, iPad & Mac. No app needed.", font=body, fill="#94A3B8")
    return img


def main() -> None:
    ASSETS.mkdir(exist_ok=True)
    master = tile(256)
    master.save(ASSETS / "syncta-256.png")
    sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256]
    # Each size is rendered separately (not downscaled from 256) so the small-size tuning is kept.
    master.save(
        ASSETS / "syncta.ico",
        sizes=[(s, s) for s in sizes],
        append_images=[tile(s) for s in sizes if s != 256],
    )
    social_preview().save(ASSETS / "social-preview.png", optimize=True)
    for f in ("syncta.ico", "syncta-256.png", "social-preview.png"):
        print(f"{f}: {(ASSETS / f).stat().st_size / 1024:.1f} KB")
    # Logos required by the sparse package (packaging/AppxManifest.xml).
    pkg = ASSETS.parent / "packaging" / "Assets"
    pkg.mkdir(parents=True, exist_ok=True)
    for name, size in (("Square150x150Logo.png", 150), ("Square44x44Logo.png", 44), ("StoreLogo.png", 50)):
        tile(size).save(pkg / name)
        print(f"packaging/Assets/{name}: {size}px")


if __name__ == "__main__":
    main()
