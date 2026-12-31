"""Packs the pictures from icon.js into macos/icons/app.icns. Usage: icon.py <folder>. Needs Pillow and imagequant."""
import io, struct, sys
from pathlib import Path
import imagequant
from PIL import Image

chunks = b""
# 16@2x, 32@2x, 128, 128@2x (also 256) and 256@2x (also 512).
for kind, size in (b"ic11", 32), (b"ic12", 64), (b"ic07", 128), (b"ic13", 256), (b"ic14", 512):
    picture = imagequant.quantize_pil_image(Image.open(Path(sys.argv[1]) / f"{size}.png").convert("RGBA"), dithering_level=1.0, max_colors=256)
    data = io.BytesIO()
    picture.save(data, "PNG", optimize=True)
    chunks += kind + struct.pack(">I", data.tell() + 8) + data.getvalue()
target = Path(__file__).parents[2] / "macos/icons/app.icns"
target.write_bytes(b"icns" + struct.pack(">I", len(chunks) + 8) + chunks)
print(target, target.stat().st_size)
