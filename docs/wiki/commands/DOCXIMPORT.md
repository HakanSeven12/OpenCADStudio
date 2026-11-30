---
summary: Converts a Word document and imports a page into the current drawing.
related: PDFIMPORT
ribbon: Insert tab › Import panel
---

## Usage

1. Run `DOCXIMPORT`, choose **Word Import (DOCX)** in the Insert ribbon, or drop a DOCX file onto an open drawing.
2. Choose a page and its placement in the import dialog.
3. Click **Import**. To place the page as one block, enable **Import as block** first.

## Requirements

LibreOffice Writer must be installed on the desktop. OpenCADStudio looks for `soffice` on PATH and in the standard installation locations. Conversion uses a temporary folder and an isolated LibreOffice profile. The resulting page uses the same import settings as [PDFIMPORT](PDFIMPORT-Command), including its raster image settings.
