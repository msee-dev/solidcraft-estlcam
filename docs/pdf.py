#!/usr/bin/env python3
"""Makes docs/handbuch.pdf from docs/handbuch.md. Needs pandoc, poppler's pdftotext, the font Inter, and Node with playwright and its Chromium.

pdf.css is the layout, pdf.js builds the cover and the contents and puts pictures beside their text. It prints twice: the first
run tells on which page each heading is, the second one writes these numbers into the contents.
"""
import json
import pathlib
import re
import subprocess

docs = pathlib.Path(__file__).resolve().parent
page = docs / "handbuch.tmp.html"
out = docs / "handbuch.pdf"
PRINT = """
const { chromium } = require('playwright'), fs = require('fs');
(async () => {
  const [url, out, script, numbers] = process.argv.slice(1);
  const browser = await chromium.launch(), page = await browser.newPage();
  await page.goto('file://' + url);
  const heads = await page.evaluate(`(${fs.readFileSync(script, 'utf8').replace(/^\\/\\/.*\\n/gm, '').trim()})(${numbers})`);
  await page.evaluate(() => Promise.all([document.fonts.ready, ...[...document.images].map(i => i.decode())]));
  await page.pdf({ path: out, preferCSSPageSize: true, printBackground: true, outline: true, tagged: true });
  await browser.close();
  console.log(JSON.stringify(heads));
})().catch(e => { console.error(e); process.exit(1); });
"""


def render(numbers):
    r = subprocess.run(["node", "-e", PRINT, page, out, docs / "pdf.js", json.dumps(numbers)], check=True, stdout=subprocess.PIPE, text=True)
    return json.loads(r.stdout)


def places(heads):
    """The page of each heading, looked for in order after the cover and the contents."""
    squeeze = lambda s: re.sub(r"\s+", "", s)
    pages = [squeeze(p) for p in subprocess.run(["pdftotext", "-layout", out, "-"], check=True, stdout=subprocess.PIPE, text=True).stdout.split("\f")]
    found, at, pos = {}, 2, 0
    for h in heads:
        want = squeeze(h["no"] + h["name"])
        for i in range(at, len(pages)):
            k = pages[i].find(want, pos if i == at else 0)
            if k >= 0:
                found[h["id"]], at, pos = i + 1, i, k + len(want)
                break
        else:
            raise SystemExit(f"heading not found in the PDF: {h}")
    return found


try:
    subprocess.run(["pandoc", "handbuch.md", "-f", "markdown+pipe_tables", "-t", "html5", "-s", "-c", "pdf.css", "-o", page.name], cwd=docs, check=True)
    first = places(render({}))
    if places(render(first)) != first:
        raise SystemExit("the page numbers moved between the two runs")
finally:
    page.unlink(missing_ok=True)
