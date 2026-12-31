#!/usr/bin/env python3
"""Makes docs/handbuch.pdf from docs/handbuch.md. Needs pandoc, and Node with playwright and its Chromium."""
import pathlib
import subprocess

docs = pathlib.Path(__file__).resolve().parent
STYLE = """
@page { size: A4; margin: 18mm 17mm 18mm }
body { font: 10.5pt/1.5 'Liberation Sans', Arial, sans-serif; color: #1c232b; margin: 0; max-width: none; padding: 0 }
header { margin: 0 0 6mm; text-align: left } h1.title { font-size: 26pt; margin: 0; text-align: left } p.subtitle { font-size: 12pt; color: #5b6672; margin: 1mm 0 0; text-align: left }
h2 { font-size: 16pt; margin: 9mm 0 3mm; padding-bottom: 1mm; border-bottom: .4mm solid #1757d1 }
h3 { font-size: 12pt; margin: 6mm 0 2mm } h2, h3 { break-after: avoid; color: #12202f }
figure { margin: 3mm 0 5mm; break-inside: avoid; text-align: center }
figure img { max-width: 100%; max-height: 92mm; border: .2mm solid #ccd3da; border-radius: 1mm }
/* Dialogs and panels all at one scale, so that their text is equally large. */
figure img[src*="gui-"] { max-height: 170mm; border: 0 } figure img[src*="gui-start"], figure img[src*="gui-werkzeuge"], figure img[src*="gui-band"] { width: 100% }
figure img[src*="gui-simulation"] { width: 80% } img[src*="gui-setup"] { width: 64mm } img[src*="gui-operation"] { width: 85mm } img[src*="gui-werkzeug."] { width: 59mm }
img[src*="gui-zuordnen"] { width: 87mm } img[src*="gui-post"] { width: 60mm } img[src*="gui-browser"] { width: 56mm }
figcaption { font-size: 9pt; color: #5b6672; margin-top: 1mm }
table { border-collapse: collapse; width: 100%; margin: 3mm 0 5mm; font-size: 9.5pt; display: table }
th, td { border: .2mm solid #ccd3da; padding: 1.4mm 2.2mm; text-align: left; vertical-align: top } th { background: #eef2f7 }
tr { break-inside: avoid } td img { width: 100%; display: block }
blockquote { margin: 4mm 0; padding: 2mm 4mm; border-left: 1mm solid #d08a1d; background: #fdf6ea; color: inherit } blockquote p { margin: 1mm 0 }
pre { background: #f4f6f8; padding: 3mm; font-size: 8.5pt; break-inside: avoid; border-radius: 1mm } code { font-family: 'Liberation Mono', monospace; font-size: .92em }
#TOC ul { list-style: none; padding-left: 5mm; margin: 1mm 0 } #TOC > ul { padding: 0 } #TOC a { color: inherit; text-decoration: none }
"""
page = docs / "handbuch.tmp.html"
style = docs / "handbuch.tmp.css"
style.write_text(STYLE)
print_page = """
const { chromium } = require('playwright');
(async () => {
  const browser = await chromium.launch();
  const page = await browser.newPage();
  await page.goto('file://' + process.argv[1]);
  await page.pdf({ path: process.argv[2], preferCSSPageSize: true, printBackground: true, outline: true, tagged: true,
    displayHeaderFooter: true, headerTemplate: '<span></span>',
    footerTemplate: '<div style="font:8px sans-serif;color:#5b6672;width:100%;text-align:center"><span class="pageNumber"></span> / <span class="totalPages"></span></div>' });
  await browser.close();
})();
"""
try:
    subprocess.run(["pandoc", "handbuch.md", "-f", "markdown+pipe_tables", "-t", "html5", "-s", "--toc", "--toc-depth=2", "-V", "toc-title=Inhalt",
                    "-c", style.name, "-o", page.name], cwd=docs, check=True)
    subprocess.run(["node", "-e", print_page, page, docs / "handbuch.pdf"], check=True)
finally:
    page.unlink(missing_ok=True)
    style.unlink(missing_ok=True)
