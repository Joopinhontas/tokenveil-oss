"""Writes the files beside it with LibreOffice itself (26.8 for these).

    python3 make.py OUT SOURCES

OUT is an empty folder, SOURCES the folder above, both absolute. It needs
libreoffice, python3-uno and nothing of the network: run it in a container
with `--network none`.

Every name is invented and stands in one place only: manifest.json says which.
"""
import json, os, subprocess, sys, time, zlib, struct
import uno
from com.sun.star.beans import PropertyValue
from com.sun.star.awt import Size, Point
from com.sun.star.text.TextContentAnchorType import AS_CHARACTER, AT_PARAGRAPH
from com.sun.star.text.ControlCharacter import PARAGRAPH_BREAK
from com.sun.star.table import CellRangeAddress, CellAddress
from com.sun.star.awt import Rectangle
from com.sun.star.util import Date

OUT, SOURCES = sys.argv[1:]
office = subprocess.Popen(["soffice", "--headless", "--norestore", "--nologo", "-env:UserInstallation=file:///tmp/profile", "--accept=pipe,name=gen;urp;"])
local = uno.getComponentContext()
resolver = local.ServiceManager.createInstanceWithContext("com.sun.star.bridge.UnoUrlResolver", local)
for _ in range(120):
    try:
        context = resolver.resolve("uno:pipe,name=gen;urp;StarOffice.ComponentContext"); break
    except Exception: time.sleep(0.5)
desktop = context.ServiceManager.createInstanceWithContext("com.sun.star.frame.Desktop", context)

FIRST = "Aline Basile Carole Damien Elsa Fabien Gaëlle Hector Irène Joël Karine Loïc Manon Noé Odile Pascal Quentin Rachel Serge Tania Ulysse Valérie Walter Xavier Yasmine Zacharie".split()
LAST = "Aubrac Bertonnel Castagnède Delvaux Estrade Fauvergne Garrigou Hennebique Izoard Jaubertie Kervadec Larronde Mouysset Nogaret Orsival Peyrolles Quintard Roumégas Sauveterre Tournemire Uzerche Vaubourg Wattrelos Ygrande Zimmerlin".split()
used = 0
manifest = {}
current = None
def v(place):
    global used
    name = f"{FIRST[used % len(FIRST)]} {LAST[(used % len(FIRST) + used // len(FIRST)) % len(LAST)]}"
    used += 1
    assert name not in {x for f in manifest.values() for x in f.values()}, name
    manifest[current][place] = name
    return name
def start(name):
    global current
    current = name
    manifest[name] = {}
def p(**args): return tuple(PropertyValue(Name=k, Value=x) for k, x in args.items())
def new(kind): return desktop.loadComponentFromURL(f"private:factory/{kind}", "_blank", 0, p(Hidden=True))
def save(doc, name, filter, **more):
    doc.storeToURL(f"file://{OUT}/{name}", p(FilterName=filter, Overwrite=True, **more))
def picture():
    raw = b"".join(b"\0" + b"\x30\x60\x90" * 40 for _ in range(30))
    chunk = lambda t, d: struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
    path = "/tmp/p.png"
    open(path, "wb").write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 40, 30, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))
    provider = context.ServiceManager.createInstanceWithContext("com.sun.star.graphic.GraphicProvider", context)
    return provider.queryGraphic(p(URL=f"file://{path}"))

DOCX = "MS Word 2007 XML"
XLSX = "Calc MS Excel 2007 XML"; PPTX = "Impress MS PowerPoint 2007 XML"

class Writer:
    def __init__(self):
        self.doc = new("swriter"); self.text = self.doc.Text; self.cursor = self.text.createTextCursor()
    def make(self, service): return self.doc.createInstance("com.sun.star." + service)
    def say(self, text, **props):
        self.cursor.gotoEnd(False)
        for k, x in props.items(): setattr(self.cursor, k, x)
        self.text.insertString(self.cursor, text, False)
        for k in props: self.cursor.setPropertyToDefault(k)
    def end(self): self.cursor.gotoEnd(False); self.text.insertControlCharacter(self.cursor, PARAGRAPH_BREAK, False)
    def line(self, text, **props): self.say(text, **props); self.end()
    def put(self, content): self.cursor.gotoEnd(False); self.text.insertTextContent(self.cursor, content, False)
    def track(self, on): self.doc.RecordChanges = on

def commented(doc, passage, filter, extension):
    """Adds a comment in the file: this build stops when a program adds one."""
    path = f"/tmp/commented.{extension}"
    doc.storeToURL("file://" + path, p(FilterName=filter, Overwrite=True))
    text = open(path, encoding="utf-8").read()
    assert text.count(passage) == 1, text.count(passage)
    text = text.replace(passage, f'<office:annotation office:name="1"><dc:creator>{v("comment author")}</dc:creator><dc:date>2026-01-05T10:00:00</dc:date><text:p>Demander à {v("comment")}</text:p></office:annotation>{passage}<office:annotation-end office:name="1"/>')
    open(path, "w", encoding="utf-8").write(text)
    return path

later = []
def convert(path, name, filter, options=""):
    """Once this program is over: see the end."""
    later.append((path, name, filter + options))

# 1. What surrounds a text.
def around():
    w = Writer(); d = w.doc
    w.line("Contrat avec " + v("body"), ParaStyleName="Heading 1")
    for style in ("Standard", "First Page"):
        page = d.StyleFamilies.getByName("PageStyles").getByName(style)
        page.HeaderIsOn = True; page.FooterIsOn = True
        page.HeaderText.String = "Suivi par " + v("header " + style)
        page.FooterText.String = "Validé par " + v("footer " + style)
    for kind in ("Footnote", "Endnote"):
        w.say("Voir la note")
        note = w.make("text." + kind); w.put(note); note.String = "D'après " + v(kind)
        w.end()
    w.line("Passage commenté")
    w.cursor.PageDescName = "First Page"
    w.line("Seconde page pour " + v("second page"))
    return commented(d, "Passage commenté", "OpenDocument Text Flat XML", "fodt")
start("01-entetes-notes-commentaires.docx")
path = around(); convert(path, current, "docx:" + DOCX)
manifest["03-entetes.pdf"] = {k: x for k, x in manifest[current].items() if not k.startswith("comment")}
convert(path, "03-entetes.pdf", "pdf:writer_pdf_Export")
manifest["04-commentaires.pdf"] = {k: x for k, x in manifest[current].items() if k != "comment author"}
convert(path, "04-commentaires.pdf", "pdf:writer_pdf_Export", ':{"ExportNotes":{"type":"boolean","value":"true"},"UseTaggedPDF":{"type":"boolean","value":"true"}}')

# 5. Tracked changes.
start("05-suivi-des-modifications.docx")
w = Writer()
w.line("Dossier remis à " + v("kept") + " hier.")
old = v("deleted")
w.line("Le premier contact était " + old + ", au siège.")
w.line("Un paragraphe entier sur " + v("deleted paragraph"))
w.line("Fin.")
w.track(True)
w.say("Ajout relu par " + v("inserted")); w.end()
def drop(text):
    s = w.doc.createSearchDescriptor(); s.SearchString = text
    found = w.doc.findFirst(s); found.String = ""
drop(old); drop("Un paragraphe entier sur " + manifest[current]["deleted paragraph"])
# Half of a name is new.
s = w.doc.createSearchDescriptor(); s.SearchString = "Dossier remis"
w.doc.findFirst(s).CharWeight = 150.0
w.track(False)
save(w.doc, current, DOCX)

# 6. Text boxes and shapes.
start("06-zones-de-texte.docx")
w = Writer()
w.line("Avant les cadres, " + v("body"))
frame = w.make("text.TextFrame"); frame.setSize(Size(7000, 2000)); frame.AnchorType = AT_PARAGRAPH
w.put(frame); frame.Text.String = "Cadre de " + v("frame")
frame.Title = "Titre " + v("frame title"); frame.Description = "Description " + v("frame description")
w.end()
for kind in ("RectangleShape", "EllipseShape", "TextShape"):
    shape = w.make("drawing." + kind); shape.setSize(Size(6000, 2000)); shape.AnchorType = AS_CHARACTER
    w.put(shape); shape.String = "Forme de " + v(kind); w.end()
group = w.make("drawing.GroupShape")
page = w.doc.DrawPage
collection = context.ServiceManager.createInstanceWithContext("com.sun.star.drawing.ShapeCollection", context)
for n in range(2):
    shape = w.make("drawing.RectangleShape"); shape.setSize(Size(4000, 1500)); shape.setPosition(Point(5000 * n, 15000)); shape.AnchorType = AT_PARAGRAPH
    w.put(shape); shape.String = "Groupe " + v(f"group {n}"); collection.add(shape)
page.group(collection)
image = w.make("text.TextGraphicObject"); image.Graphic = picture(); image.setSize(Size(3000, 2000)); image.AnchorType = AS_CHARACTER
w.put(image); image.Title = "Photo"; image.Description = "Portrait de " + v("picture description")
w.end()
save(w.doc, current, DOCX)
manifest["07-zones-de-texte.pdf"] = {k: x for k, x in manifest[current].items() if "title" not in k and "description" not in k}
save(w.doc, "07-zones-de-texte.pdf", "writer_pdf_Export")

# 8. Tables, lists, sections, columns, hidden text, names cut by a format.
start("08-tableaux-et-mises-en-forme.docx")
w = Writer()
table = w.make("text.TextTable"); table.initialize(3, 3); w.put(table)
table.getCellByName("A1").String = "Nom"; table.getCellByName("A2").String = v("cell")
inner = w.make("text.TextTable"); inner.initialize(1, 2)
cell = table.getCellByName("B2"); cell.insertTextContent(cell.createTextCursor(), inner, False)
inner.getCellByName("B1").String = v("inner table")
r = table.getCellRangeByName("A3:C3"); cur = table.createCursorByCellName("A3"); cur.gotoCellByName("C3", True); cur.mergeRange()
table.getCellByName("A3").String = "Fusion " + v("merged cell")
w.end()
for n in range(2): w.line("Point " + v(f"list {n}"), NumberingStyleName="List 1")
name = v("half bold"); first, last = name.split(" ")
w.say("Écrire à " + first[:3]); w.say(first[3:] + " ", CharWeight=150.0); w.say(last[:4], CharPosture=uno.Enum("com.sun.star.awt.FontSlant", "ITALIC")); w.say(last[4:], CharColor=0xFF0000); w.say(" vite."); w.end()
name = v("no-break space"); w.line("Voir " + name.replace(" ", "\u00a0") + " demain.")
w.line("Texte caché : " + v("hidden text"), CharHidden=True)
w.line("Petites capitales : " + v("small caps"), CharCaseMap=4)
section = w.make("text.TextSection"); section.Name = "Section " + v("section name"); columns = w.make("text.TextColumns"); columns.setColumnCount(2); section.TextColumns = columns
w.cursor.gotoEnd(False); w.text.insertTextContent(w.cursor, section, False); section.Anchor.String = "Colonnes " + v("section")
w.end()
w.line("Écrire", HyperLinkURL="mailto:" + v("link").replace(" ", ".") + "@exemple.example")
mark = w.make("text.Bookmark"); mark.Name = "Signet " + v("bookmark"); w.put(mark); w.end()
w.say("Saut\tde ligne\n" + v("after a line break")); w.end()
save(w.doc, current, DOCX)

# 9. Fields, properties, index, form.
start("09-champs-et-proprietes.docx")
w = Writer(); d = w.doc
props = d.DocumentProperties
props.Title = "Titre " + v("title"); props.Author = v("author"); props.Subject = "Objet " + v("subject"); props.Keywords = (v("keyword"),); props.Description = "Résumé " + v("summary")
props.UserDefinedProperties.addProperty("Client", 0, v("custom property"))
for field, label in (("docinfo.Title", "Titre"), ("docinfo.Custom", "Client")):
    f = w.make("text.textfield." + field)
    if "Custom" in field: f.Name = "Client"
    w.say(label + " : "); w.put(f); w.end()
f = w.make("text.textfield.Input"); f.Content = v("input field"); f.Hint = "Aide " + v("input hint"); w.put(f); w.end()
f = w.make("text.textfield.DropDown"); f.Items = ("Choix", v("list item")); f.Name = "Liste"; w.put(f); w.end()
f = w.make("text.textfield.PlaceHolder") if False else None
master = d.createInstance("com.sun.star.text.fieldmaster.User"); master.Name = "Responsable"; master.Content = v("variable")
f = w.make("text.textfield.User"); f.attachTextFieldMaster(master); w.say("Variable : "); w.put(f); w.end()
mark = w.make("text.DocumentIndexMark"); mark.setMarkEntry("Index " + v("index entry")); w.put(mark); w.say("Mot indexé"); w.end()
w.line("Chapitre " + v("heading"), ParaStyleName="Heading 2")
toc = w.make("text.ContentIndex"); toc.CreateFromOutline = True; w.put(toc); toc.update(); w.end()
d.TextFields.refresh()
save(w.doc, current, DOCX)

# 10 to 13. A workbook.
start("10-classeur.xlsx")
c = new("scalc"); sheets = c.Sheets
one = sheets.getByIndex(0); one.Name = "Clients"
one.getCellRangeByName("A1").String = "Nom"; one.getCellRangeByName("B1").String = "Ville"
one.getCellRangeByName("A2").String = v("cell"); one.getCellRangeByName("B2").String = "Lyon"
one.getCellRangeByName("A3").Formula = '="Dossier de " & A2'
one.getCellRangeByName("A4").Formula = '="Constante ' + v("formula constant") + '"'
one.getCellRangeByName("A5").Formula = "=IF(1=1;A2;\"" + v("formula branch") + "\")"
one.getCellRangeByName("C2").Value = 33612345678.0
one.getCellRangeByName("D2").Formula = "1984-03-12"
rich = one.getCellRangeByName("A6"); name = v("rich text"); rich.String = "Voir " + name
cursor = rich.createTextCursor(); cursor.gotoStart(False); cursor.goRight(8, False); cursor.goRight(5, True); cursor.CharWeight = 150.0
one.getCellRangeByName("A7").String = "Deux\nlignes " + v("second line")
one.Annotations.insertNew(CellAddress(0, 1, 1), "Note sur " + v("note"))
hidden = v("hidden row"); one.getCellRangeByName("A9").String = hidden; one.Rows.getByIndex(8).IsVisible = False
one.getCellRangeByName("H2").String = v("hidden column"); one.Columns.getByIndex(7).IsVisible = False
one.getCellRangeByName("A10").String = "Fusion " + v("merged"); one.getCellRangeByName("A10:C10").merge(True)
check = one.getCellRangeByName("B12"); rule = check.Validation; rule.Type = uno.Enum("com.sun.star.sheet.ValidationType", "LIST"); rule.setFormula1('"Oui";"' + v("list of choices") + '"'); rule.InputTitle = "Saisie"; rule.InputMessage = "Aide " + v("input message"); rule.ErrorMessage = "Erreur " + v("error message"); check.Validation = rule
link = c.createInstance("com.sun.star.text.TextField.URL"); link.Representation = "Lien " + v("link text"); link.URL = "https://exemple.example/" + v("link address").replace(" ", "-")
cell = one.getCellRangeByName("A13"); cell.insertTextContent(cell.createTextCursor(), link, False)
shape = c.createInstance("com.sun.star.drawing.RectangleShape"); shape.setSize(Size(6000, 2000)); shape.setPosition(Point(12000, 5000)); one.DrawPage.add(shape); shape.String = "Forme " + v("shape")
style = c.StyleFamilies.getByName("PageStyles").getByName("Default"); style.HeaderIsOn = True
content = style.RightPageHeaderContent; content.LeftText.String = "Imprimé par " + v("page header"); style.RightPageHeaderContent = content
content = style.RightPageFooterContent; content.CenterText.String = "Bas " + v("page footer"); style.RightPageFooterContent = content
for n, (a, b) in enumerate((("Ville", "Total"), ("Lyon", 3.0), ("Nice", 5.0))):
    one.getCellByPosition(4, 14 + n).String = a
    if isinstance(b, str): one.getCellByPosition(5, 14 + n).String = b
    else: one.getCellByPosition(5, 14 + n).Value = b
one.getCellRangeByName("E16").String = v("chart label")
one.Charts.addNewByName("Graphe", Rectangle(12000, 9000, 9000, 6000), (one.getCellRangeByName("E15:F17").RangeAddress,), True, True)
chart = one.Charts.getByIndex(0).EmbeddedObject; chart.HasMainTitle = True; chart.Title.String = "Ventes de " + v("chart title")
sheets.insertNewByName("Masquée", 1); two = sheets.getByName("Masquée"); two.getCellRangeByName("B3").String = v("hidden sheet"); two.IsVisible = False
third = "Suivi " + v("sheet name"); sheets.insertNewByName(third, 2); three = sheets.getByName(third)
three.getCellRangeByName("A1").String = "Solde"; three.getCellRangeByName("A2").Value = 12.0
one.getCellRangeByName("B9").Formula = f"=$'{third}'.A2*2"
c.NamedRanges.addNewByName("Plage_" + v("name of a range").replace(" ", "_").replace("ë", "e").replace("é", "e").replace("è", "e").replace("ï", "i"), "$Clients.$A$2", CellAddress(0, 0, 0), 0)
c.DocumentProperties.Author = v("author")
save(c, current, XLSX)
gone = ("formula branch", "note", "list of choices", "input message", "error message", "link address", "hidden sheet", "hidden row", "hidden column", "name of a range", "author", "sheet name")
manifest["11-classeur.pdf"] = {k: x for k, x in manifest[current].items() if k not in gone}
save(c, "11-classeur.pdf", "calc_pdf_Export")
for name, options in (("12-export-windows.csv", "59,34,ANSI,1"), ("13-export-utf8.csv", "44,34,76,1")):
    manifest[name] = {k: manifest["10-classeur.xlsx"][k] for k in ("cell", "formula constant", "rich text", "second line", "hidden row", "hidden column", "merged", "link text", "chart label")}
    save(c, name, "Text - txt - csv (StarCalc)", FilterOptions=options)

# 14, 15. Slides.
start("14-presentation.pptx")
i = new("simpress"); pages = i.DrawPages
one = pages.getByIndex(0); one.Layout = 0
def box(page, text, y=1000, kind="TextShape"):
    s = i.createInstance("com.sun.star.drawing." + kind); s.setSize(Size(12000, 2000)); s.setPosition(Point(1000, y)); page.add(s); s.String = text; return s
shapes = [one.getByIndex(n) for n in range(one.Count)]
shapes[0].String = "Réunion avec " + v("title")
if len(shapes) > 1: shapes[1].String = "Sous-titre " + v("subtitle")
box(one, "Texte libre " + v("text box"), 9000); box(one, "Forme " + v("shape"), 12000, "RectangleShape")
one.NotesPage.getByIndex(1).String = "Rappeler " + v("speaker note")
one.IsFooterVisible = True; one.FooterText = "Pied " + v("footer")
pages.insertNewByIndex(1); two = pages.getByIndex(1); two.Visible = False; two.Layout = 20
box(two, "Diapositive cachée " + v("hidden slide"))
pages.insertNewByIndex(2); three = pages.getByIndex(2); three.Layout = 20
t = i.createInstance("com.sun.star.drawing.TableShape"); t.setSize(Size(16000, 4000)); t.setPosition(Point(1000, 3000)); three.add(t)
t.Model.Columns.insertByIndex(0, 1); t.Model.Rows.insertByIndex(0, 1)
t.Model.getCellByPosition(0, 0).String = "Nom"; t.Model.getCellByPosition(1, 1).String = v("table")
bag = context.ServiceManager.createInstanceWithContext("com.sun.star.drawing.ShapeCollection", context)
for n in range(2): bag.add(box(three, "Groupe " + v(f"group {n}"), 9000 + 3000 * n, "RectangleShape"))
three.group(bag)
image = i.createInstance("com.sun.star.drawing.GraphicObjectShape"); image.setSize(Size(3000, 2000)); image.setPosition(Point(20000, 1000)); three.add(image); image.Graphic = picture(); image.Title = "Photo"; image.Description = "Portrait " + v("picture description")
box(i.MasterPages.getByIndex(0), "Modèle " + v("master"), 15000)
three.Name = "Page " + v("slide name")
i.DocumentProperties.Title = "Présentation " + v("property title")
save(i, current, PPTX)
gone = ("speaker note", "hidden slide", "picture description", "comment author", "comment", "slide name", "property title")
manifest["15-presentation.pdf"] = {k: x for k, x in manifest[current].items() if k not in gone}
save(i, "15-presentation.pdf", "impress_pdf_Export")

# 16. A letter, then the same as a PDF made of narrow columns and of hyphenated lines.
start("16-lettre-en-colonnes.pdf")
w = Writer()
page = w.doc.StyleFamilies.getByName("PageStyles").getByName("Standard")
columns = w.make("text.TextColumns"); columns.setColumnCount(2); columns.AutomaticDistance = 800; page.TextColumns = columns
for n in range(12):
    w.line("Nous avons rencontré " + v(f"column {n}") + " pour parler du chantier, des délais, des pénalités et de la suite à donner au dossier en cours de traitement.", ParaAdjust=uno.Enum("com.sun.star.style.ParagraphAdjust", "BLOCK"))
save(w.doc, current, "writer_pdf_Export")
manifest["17-formulaire.pdf"] = {}
current = "17-formulaire.pdf"
w = Writer(); w.line("Formulaire de " + v("body"))
def control(kind, y, **props):
    shape = w.make("drawing.ControlShape"); shape.setSize(Size(8000, 800)); shape.setPosition(Point(2000, y)); shape.AnchorType = AT_PARAGRAPH
    model = w.make("form.component." + kind)
    for k, x in props.items(): setattr(model, k, x)
    shape.Control = model; w.doc.DrawPage.add(shape)
control("TextField", 6000, Name="nom", DefaultText=v("field value"), Text=manifest[current]["field value"])
control("ListBox", 8000, Name="liste", StringItemList=("Choix", v("list item")), DefaultSelection=(1,), SelectedItems=(1,), Dropdown=True)
control("CheckBox", 10000, Name="case", Label="Accord de " + v("check box label"))
export = uno.Any("[]com.sun.star.beans.PropertyValue", p(ExportFormFields=True, FormsType=0))
save(w.doc, current, "writer_pdf_Export", FilterData=export)
manifest["18-formulaire.docx"] = dict(manifest[current]); save(w.doc, "18-formulaire.docx", DOCX)

# 19 to 21. Files of another program, opened and saved again.
for source, name, filter in (("contract.docx", "19-contrat-repris.docx", DOCX), ("clients.xlsx", "20-clients-repris.xlsx", XLSX), ("meeting.pptx", "21-reunion-reprise.pptx", PPTX)):
    manifest[name] = {n: n for n in ("Zoé Lebrun",)}
    convert(f"{SOURCES}/{source}", name, f"{name[-4:]}:{filter}")

manifest = {k: x for k, x in manifest.items()}
json.dump(manifest, open(f"{OUT}/manifest.json", "w"), ensure_ascii=False, indent=1)
print(len(manifest), "files", sum(map(len, manifest.values())), "values")
try: desktop.terminate()
except Exception: pass
office.wait()
import shutil
for path, name, filter in later:
    kind = filter.split(":")[0]
    subprocess.run(["soffice", "--headless", "-env:UserInstallation=file:///tmp/profile", "--convert-to", filter, path, "--outdir", "/tmp/converted"], check=True, stdout=subprocess.DEVNULL)
    shutil.copy(f"/tmp/converted/{os.path.splitext(os.path.basename(path))[0]}.{kind}", f"{OUT}/{name}")
