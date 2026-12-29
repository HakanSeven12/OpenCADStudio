---
summary: Converts a Word document and imports a page into the current drawing.
related: PDFIMPORT, INSERTOBJ
ribbon: Insert tab › Import panel (Import list)
---

## Usage

1. Run `DOCXIMPORT`, choose **Word Import (DOCX)** in the Insert ribbon, or drop a DOCX file onto an open drawing and choose **Import page**.
2. Choose a page and its placement in the import dialog.
3. Click **Import**. To place the page as one block, enable **Import as block** first.

## Requirements

LibreOffice Writer must be installed to import the page. OpenCADStudio looks for `soffice` on PATH and in the standard installation locations. Conversion uses a temporary folder and an isolated LibreOffice profile. The resulting page uses the same import settings as [PDFIMPORT](PDFIMPORT-Command), including its raster image settings.

## Embed a Word document

Choose **Embed Word document** after dropping a DOCX, or select the DOCX in [INSERTOBJ](INSERTOBJ-Command). The DWG stores the original file as an OLE object. Double-click the object to open the document in the system's default application.

LibreOffice can provide a first-page preview. If the preview is unavailable, the drawing and plot show only a file card. Use **Import page** when the Word page must appear on the plot, and check the plot preview before printing.
