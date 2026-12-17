"""Writes the test documents next to this file. All their content is invented.

Needs reportlab, pypdf, cryptography, Pillow and a TrueType font:
python3 make.py /path/to/Arial.ttf
"""
import io, struct, sys, zlib
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont
from pypdf import PdfReader, PdfWriter
from reportlab.lib.utils import ImageReader
from reportlab.pdfgen import canvas

HERE = Path(__file__).parent
FONT = sys.argv[1]
WIDTH, HEIGHT = 595, 842  # A4 in points
ROWS = [
    ("Ruta", "Comisión", "Monto", "Desde"),
    ("Bogotá", "8,16%", "$1.063.424", "06/11/2028"),
    ("Ñuñoa", "3,64%", "$1.383.299", "19AUG27"),
]
COLUMNS = (60, 200, 310, 430)


def pdf(name, *pages):
    c = canvas.Canvas(str(HERE / name), pagesize=(WIDTH, HEIGHT), invariant=1)
    for draw in pages:
        draw(c)
        c.showPage()
    c.save()


def table(c):
    c.setFont("Helvetica", 18)
    c.drawString(60, 760, "Convenio de Comisión 6627")
    c.setFont("Helvetica", 11)
    for i, row in enumerate(ROWS):
        for x, cell in zip(COLUMNS, row):
            c.drawString(x, 700 - i * 24, cell)


def second(c):
    c.setFont("Helvetica", 11)
    c.drawString(60, 760, "Segunda página del convenio")


def picture(scale=2):
    """The same page as pixels."""
    image = Image.new("L", (WIDTH * scale, HEIGHT * scale), 255)
    draw = ImageDraw.Draw(image)
    put = lambda x, y, size, text: draw.text(
        (x * scale, (HEIGHT - y) * scale), text, 0, ImageFont.truetype(FONT, size * scale), anchor="ls"
    )
    put(60, 760, 18, "Convenio de Comisión 6627")
    for i, row in enumerate(ROWS):
        for x, cell in zip(COLUMNS, row):
            put(x, 700 - i * 24, 11, cell)
    return image


def scan(c):
    c.drawImage(ImageReader(picture()), 0, 0, WIDTH, HEIGHT)
    # The OCR layer of some other program, wrong on purpose.
    text = c.beginText(60, 700)
    text.setFont("Helvetica", 11)
    text.setTextRenderMode(3)
    text.textLine("Texto invisible equivocado 99/99/9999")
    c.drawText(text)


def mixed(c):
    table(c)
    note = Image.new("L", (900, 300), 255)
    ImageDraw.Draw(note).text((40, 100), "Vigencia 21/10/2028", 0, ImageFont.truetype(FONT, 64))
    c.drawImage(ImageReader(note), 60, 400, 450, 150)


def huge():
    chunk = lambda kind, data: struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    header = struct.pack(">IIBBBBB", 100_000, 100_000, 8, 0, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(b"\0")) + chunk(b"IEND", b"")


pdf("text.pdf", table, second)
pdf("scan.pdf", scan)
pdf("mixed.pdf", mixed)
pdf("blank.pdf", lambda c: None)

writer = PdfWriter(PdfReader(HERE / "text.pdf"))
writer.encrypt("changeme", algorithm="AES-256")
writer.write(HERE / "locked.pdf")

picture().save(HERE / "page.png", optimize=True)
# Orientation 6: the camera was turned, so the stored pixels lie on their side.
exif = Image.Exif()
exif[0x0112] = 6
picture().convert("RGB").transpose(Image.Transpose.ROTATE_90).save(HERE / "turned.jpg", quality=70, exif=exif)
(HERE / "huge.png").write_bytes(huge())
