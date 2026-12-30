"""Turns the pictures from page.js into what the READMEs use. The hero stays PNG, the rest is WebP."""
from pathlib import Path
from PIL import Image

for file in Path(__file__).parent.with_name("readme").glob("*.png"):
    if not file.name.startswith(("section-", "download-windows", "download-macos", "festivals")):
        continue
    picture = Image.open(file).convert("RGBA")
    if file.name.startswith("download"):
        # Room underneath, for when the two stack on a phone.
        roomy = Image.new("RGBA", (picture.width, picture.height + 24))
        roomy.paste(picture)
        picture = roomy
    picture.save(file.with_suffix(".webp"), quality=93, method=6)
    file.unlink()
