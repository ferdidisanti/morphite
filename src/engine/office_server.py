# Runs in the Python of LibreOffice. It keeps one hidden LibreOffice open and gives it one file after the other,
# because each new start takes seconds. Each line of the input is a file, and each line of the output an answer.
import queue, subprocess, sys, threading, time
import uno
from com.sun.star.beans import PropertyValue

office, profile, pipe = sys.argv[1:4]


def options(**values):
    return tuple(PropertyValue(name, 0, value, 0) for name, value in values.items() if value != "")


program = subprocess.Popen(
    [office, "--headless", "--norestore", "--nolockcheck", "--nodefault", "--nofirststartwizard",
     "-env:UserInstallation=" + profile, "--accept=pipe,name=" + pipe + ";urp;"],
    stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
here = uno.getComponentContext()
resolver = here.ServiceManager.createInstanceWithContext("com.sun.star.bridge.UnoUrlResolver", here)
while True:
    try:
        there = resolver.resolve("uno:pipe,name=" + pipe + ";urp;StarOffice.ComponentContext")
        break
    except Exception:
        if program.poll() is not None:
            sys.exit(1)
        time.sleep(0.05)
service = lambda name: there.ServiceManager.createInstanceWithContext(name, there)
desktop = service("com.sun.star.frame.Desktop")
# LibreOffice ends with its last document, so an empty one stays open.
empty = desktop.loadComponentFromURL("private:factory/swriter", "_blank", 0, options(Hidden=True))
# The first export loads what the next ones need. With new settings, LibreOffice can end during it, and then the app starts it again.
empty.storeToURL(profile + "/first.pdf", options(FilterName="writer_pdf_Export"))


def set_strip(on):
    path = options(nodepath="/org.openoffice.Office.Common/Security/Scripting")
    access = service("com.sun.star.configuration.ConfigurationProvider").createInstanceWithArguments(
        "com.sun.star.configuration.ConfigurationUpdateAccess", path)
    access.RemovePersonalInfoOnSaving = on
    access.commitChanges()


def lines(page):
    """The text of a drawn page from top to bottom. LibreOffice has one shape for each piece of a line."""
    parts = []
    todo = [page.getByIndex(i) for i in range(page.Count)]
    while todo:
        shape = todo.pop()
        if shape.supportsService("com.sun.star.drawing.GroupShape"):
            todo += [shape.getByIndex(i) for i in range(shape.Count)]
        elif hasattr(shape, "getString") and shape.getString().strip():
            place, size = shape.Position, shape.Size
            parts.append((place.Y + size.Height / 2, place.X, place.X + size.Width, size.Height, shape.getString().strip()))
    rows = []
    for part in sorted(parts):
        # The middle of a piece in the same line is less than half a line away.
        if rows and abs(rows[-1][0][0] - part[0]) < min(rows[-1][0][3], part[3]) / 2:
            rows[-1].append(part)
        else:
            rows.append([part])
    for row in rows:
        row.sort(key=lambda part: part[1])
        text = row[0][4]
        for before, part in zip(row, row[1:]):
            text += ("\t" if part[1] - before[2] > 2 * part[3] else " ") + part[4]
        yield text


def write_text(document, target):
    pages = document.DrawPages
    text = "\r\n\r\n".join("\r\n".join(lines(pages.getByIndex(i))) for i in range(pages.Count))
    with open(uno.fileUrlToSystemPath(target), "w", encoding="utf-8-sig", newline="") as file:
        file.write(text + "\r\n")


def convert(source, reader, reading, target, writer, writing, strip):
    set_strip(strip == "1")
    # 0 runs no macros, and 0 updates no links.
    document = desktop.loadComponentFromURL(source, "_blank", 0, options(
        Hidden=True, ReadOnly=True, MacroExecutionMode=0, UpdateDocMode=0, FilterName=reader, FilterOptions=reading))
    if document is None:
        return "closed"
    try:
        if reader == "draw_pdf_import":
            write_text(document, target)
            return "done"
        document.storeToURL(target, options(FilterName=writer, FilterOptions=writing))
    finally:
        document.close(True)
    return "done"


def answer(text):
    sys.stdout.buffer.write((" ".join(text.split()) + "\n").encode())
    sys.stdout.buffer.flush()


def read():
    for line in sys.stdin.buffer:
        files.put(line)
    files.put(None)


files = queue.Queue()
threading.Thread(target=read, daemon=True).start()
answer("ready")
try:
    line = files.get(timeout=0.3)
except queue.Empty:
    # There is time to load what a PDF needs.
    desktop.loadComponentFromURL(profile + "/first.pdf", "_blank", 0, options(Hidden=True, FilterName="writer_pdf_import")).close(True)
    line = files.get()
while line:
    try:
        answer(convert(*line.decode().rstrip("\r\n").split("\x1f")))
    except Exception as e:
        # This fails too if LibreOffice is gone.
        empty.getURL()
        answer("closed" if "loadComponentFromURL" in str(e) or "Unsupported URL" in str(e) else "bad " + str(e))
    line = files.get()
