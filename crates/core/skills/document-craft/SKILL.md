---
name: document-craft
description: Produces polished office documents and reports as files: Word (python-docx), PowerPoint (python-pptx), Excel (openpyxl) and PDF (from HTML or reportlab), with real structure, styles and charts. Use when the deliverable is a .docx, .pptx, .xlsx or .pdf file.
---

# Document craft

## Steps
1. Confirm the format and audience; outline the content before generating files.
2. Word: python-docx with real heading styles (so a table of contents works), consistent fonts, tables with header rows, page numbers in the footer.
3. PowerPoint: python-pptx; one message per slide as the title; at most ~30 words of body; charts as native chart objects or high-resolution images; speaker notes for detail.
4. Excel: openpyxl; a clean data sheet (one header row, typed columns, frozen panes, filters) plus a summary sheet with formulas (not hard-coded results) and charts.
5. PDF: render HTML/CSS (for example with a headless browser or WeasyPrint if installed) for designed reports; embed fonts.
6. Open or re-read the output to check it (for example convert to PDF or images and look) before delivering.

## Checks
- Styles, not manual formatting; numbers formatted with units; no placeholder text left.
