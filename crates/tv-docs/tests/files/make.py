"""Writes the files beside it, with the libraries people use to make them.

    pip install python-docx openpyxl python-pptx reportlab
    python make.py

Every name and number is invented.
"""

import io
import os

import docx
import openpyxl
import pptx
from docx.enum.section import WD_SECTION
from docx.opc.constants import RELATIONSHIP_TYPE
from docx.oxml import OxmlElement
from docx.oxml.ns import qn
from openpyxl.chart import BarChart, Reference
from openpyxl.comments import Comment
from PIL import Image
from pptx.chart.data import CategoryChartData
from pptx.enum.chart import XL_CHART_TYPE
from pptx.util import Inches
from reportlab.lib.pagesizes import A4
from reportlab.pdfgen import canvas
from reportlab.platypus import Paragraph, SimpleDocTemplate, Table
from reportlab.lib.styles import getSampleStyleSheet

HERE = os.path.dirname(os.path.abspath(__file__))


def path(name):
    return os.path.join(HERE, name)


def picture():
    data = io.BytesIO()
    Image.new("RGB", (40, 40), "navy").save(data, "PNG")
    data.seek(0)
    return data


def link(paragraph, text, address):
    target = paragraph.part.relate_to(address, RELATIONSHIP_TYPE.HYPERLINK, is_external=True)
    element = OxmlElement("w:hyperlink")
    element.set(qn("r:id"), target)
    run = OxmlElement("w:r")
    inside = OxmlElement("w:t")
    inside.text = text
    run.append(inside)
    element.append(run)
    paragraph._p.append(element)


def word():
    file = docx.Document()
    file.core_properties.author = "Property Author"
    first = file.sections[0]
    first.header.paragraphs[0].text = "Header of Zoé Lebrun"
    first.footer.paragraphs[0].text = "Footer of Max Morel"
    file.add_heading("Contract with Zoé Lebrun", 1)
    paragraph = file.add_paragraph("Signed by Zoé ")
    # A name cut in runs by its formatting.
    paragraph.add_run("Leb").bold = True
    paragraph.add_run("run on Monday.")
    file.add_comment(paragraph.runs, text="Call Ada Petit first", author="Luc Roux", initials="LR")
    paragraph = file.add_paragraph("Write to ")
    link(paragraph, "the contact", "mailto:alice.martin@example.com")
    file.add_paragraph("First point", style="List Bullet")
    table = file.add_table(rows=2, cols=2)
    for cell, text in zip(
        (c for row in table.rows for c in row.cells),
        ["Name", "Phone", "Max Morel", "01 99 00 12 34"],
    ):
        cell.text = text
    inner = table.cell(1, 1).add_table(rows=1, cols=1)
    inner.cell(0, 0).text = "Inner cell"
    deleted = file.add_paragraph("Kept ")
    change = OxmlElement("w:del")
    change.set(qn("w:author"), "Luc Roux")
    run = OxmlElement("w:r")
    gone = OxmlElement("w:delText")
    gone.text = "removed words"
    run.append(gone)
    change.append(run)
    deleted._p.append(change)
    file.add_picture(picture())
    second = file.add_section(WD_SECTION.NEW_PAGE)
    second.header.is_linked_to_previous = False
    second.header.paragraphs[0].text = "Second header"
    file.add_paragraph("Last page")
    file.save(path("contract.docx"))


def excel():
    file = openpyxl.Workbook()
    sheet = file.active
    sheet.title = "Clients"
    sheet.append(["Name", "IBAN", "Since", "Total"])
    sheet.append(["Zoé Lebrun", "FR76 3000 6000 0112 3456 7890 189", "2026-01-05", 1250.5])
    sheet.append(["Max Morel", 33612345678, None, "=SUM(D2:D2)"])
    sheet["A2"].comment = Comment("Prefers Ada Petit", "Luc Roux")
    sheet["A3"].hyperlink = "https://example.com/max-morel"
    sheet.merge_cells("A5:D5")
    sheet["A5"] = "Merged note"
    sheet.oddHeader.center.text = "Printed header"
    sheet.oddFooter.center.text = "Printed footer"
    sheet.column_dimensions["B"].hidden = True
    sheet.row_dimensions[3].hidden = True
    chart = BarChart()
    chart.title = "Sales chart"
    chart.add_data(Reference(sheet, min_col=4, min_row=1, max_row=3), titles_from_data=True)
    sheet.add_chart(chart, "F2")
    hidden = file.create_sheet("Hidden list")
    hidden["A1"] = "Hidden Ada Petit"
    hidden.sheet_state = "hidden"
    secret = file.create_sheet("Very hidden")
    secret["C7"] = "Very hidden Luc Roux"
    secret.sheet_state = "veryHidden"
    file.save(path("clients.xlsx"))


def powerpoint():
    file = pptx.Presentation()
    slide = file.slides.add_slide(file.slide_layouts[1])
    slide.shapes.title.text = "Meeting with Zoé Lebrun"
    slide.placeholders[1].text = "First bullet\nSecond bullet"
    slide.notes_slide.notes_text_frame.text = "Tell Max Morel"
    box = slide.shapes.add_textbox(Inches(1), Inches(5), Inches(3), Inches(1))
    run = box.text_frame.paragraphs[0].add_run()
    run.text = "Linked text"
    run.hyperlink.address = "https://example.com/zoe"
    group = slide.shapes.add_group_shape()
    group.shapes.add_textbox(0, 0, Inches(1), Inches(1)).text_frame.text = "Inside a group"
    slide = file.slides.add_slide(file.slide_layouts[5])
    slide.shapes.title.text = "Figures"
    table = slide.shapes.add_table(2, 2, Inches(1), Inches(2), Inches(4), Inches(1)).table
    for row, texts in enumerate([["Name", "City"], ["Ada Petit", "Lyon"]]):
        for column, text in enumerate(texts):
            table.cell(row, column).text = text
    data = CategoryChartData()
    data.categories = ["North", "South"]
    data.add_series("Visits", (3, 5))
    slide.shapes.add_chart(
        XL_CHART_TYPE.BAR_CLUSTERED, Inches(1), Inches(4), Inches(3), Inches(2), data
    )
    slide.shapes.add_picture(picture(), Inches(6), Inches(6))
    hidden = file.slides.add_slide(file.slide_layouts[6])
    hidden.shapes.add_textbox(0, 0, Inches(3), Inches(1)).text_frame.text = "On a hidden slide"
    hidden._element.set("show", "0")
    file.save(path("meeting.pptx"))


def pdf():
    styles = getSampleStyleSheet()

    def edges(page, _):
        page.drawString(60, 810, "Header of Zoé Lebrun")
        page.drawString(60, 30, "Page %d" % page.getPageNumber())

    story = [
        Paragraph("Report for Max Morel", styles["Heading1"]),
        Paragraph(
            'Write to <a href="mailto:alice.martin@example.com">the contact</a> about the '
            "effective office file. " * 12,
            styles["BodyText"],
        ),
        Table([["Name", "Phone"], ["Ada Petit", "01 99 00 12 34"]]),
    ]
    document = SimpleDocTemplate(path("report.pdf"), pagesize=A4, title="Title of the file")
    document.build(story, onFirstPage=edges, onLaterPages=edges)

    scan = canvas.Canvas(path("scan.pdf"), pagesize=A4)
    image = io.BytesIO()
    Image.new("RGB", (600, 800), "white").save(image, "PNG")
    image.seek(0)
    from reportlab.lib.utils import ImageReader

    scan.drawImage(ImageReader(image), 0, 0, 595, 842)
    scan.save()

    locked = canvas.Canvas(path("locked.pdf"), pagesize=A4, encrypt="fictitious")
    locked.drawString(60, 700, "Locked text")
    locked.save()


def photo():
    from PIL import ImageDraw, ImageFont

    image = Image.new("L", (900, 200), "white")
    font = ImageFont.load_default(size=40)
    ImageDraw.Draw(image).text((40, 70), "The warranty ends in May 2031.", "black", font)
    image.save(path("photo.png"), "PNG")


def plain():
    with open(path("notes.md"), "w", encoding="utf-8") as file:
        file.write("# Notes\n\nCall [Zoé Lebrun](mailto:alice.martin@example.com).\n\n- tea\n")
    # As Excel in French writes it.
    with open(path("export.csv"), "w", encoding="cp1252", newline="") as file:
        file.write('Nom;Ville\r\n"Lebrun, Zoé";Évry\r\nMax Morel;Lyon\r\n')


if __name__ == "__main__":
    word()
    excel()
    powerpoint()
    pdf()
    photo()
    plain()
