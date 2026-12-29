---
summary: Attaches a DWG or DXF drawing or an IFC floor plan as an external reference.
related: XREF, ATTACH, XCLIP, XOPEN, XRELOAD, EXTERNALREFERENCES
ribbon: Insert tab › Reference panel (Attach drop-down)
---

## Usage
1. Run `XATTACH`. In the file dialog, choose a DWG, DXF, backup drawing or IFC file.
   A file name typed after the command skips the file dialog; the name of a point cloud (RCP, RCS, LAS or LAZ) goes on to the [`POINTCLOUDATTACH`](POINTCLOUDATTACH-Command) dialog.
2. In the Attach External Reference dialog, check the settings and click **OK**.
3. Answer the prompts for every value marked **Specify On-screen**:
   - `Specify insertion point or [Scale/X/Y/Z/Rotate/PScale/PX/PY/PZ/PRotate]:`
   - `Enter X scale factor, specify opposite corner, or [Corner/XYZ] <1>:` and `Enter Y scale factor <use X scale factor>:`
   - `Specify rotation angle <0>:`

For an IFC file, **IFC Floor Plan** opens with **XREF** selected. Choose the storey and enter the cut height and view depth in metres. Choose the drawing origin, enter X and Y in drawing units, or choose **On screen** to pick the insertion point after clicking **Attach**. Choose a quarter turn or enter a rotation in degrees. Positive values turn the plan counterclockwise about the insertion point.

- **Standard** puts cut lines on `IFC-CUT` and visible lines below the cut on `IFC-PROJECTION`, including site geometry. Existing references that use `IFC-TERRAIN` keep their original layer scheme.
- **By object type** lists the classes with geometry in the loaded model. The selected floor plan uses only the layers it needs. For example, `IfcWallStandardCase` and `IfcWall` share `IFC-WALL`.
- **Current layer** uses the active drawing layer for the insertion. The reference geometry inherits it through layer 0.

The host DWG or DXF stores the source path, plan settings, insertion point and rotation. Use `XRELOAD` to update a linked plan. To create an independent copy in the current drawing, select **Loose objects** or **Block** instead.

In the web app, the browser keeps the selected IFC bytes for the current session. To update an IFC or supply a missing source, drop the IFC with the matching filename on the page, then run `XRELOAD` or use **Refresh** in External References. A fresh browser session needs the referenced IFC files again.

## Dialog
| Setting | What it does |
|---|---|
| **Name** / **Browse...** | The drawing to attach; Browse picks another file. A preview is shown. |
| **Reference Type** | **Attachment** shows the reference in drawings that reference this one too; **Overlay** does not. |
| **Scale** | The X, Y and Z scale, or **Specify On-screen**. **Uniform Scale** keeps them equal. |
| **Insertion point** | The X, Y and Z of the insertion point, or **Specify On-screen**. |
| **Path type** | How the path is stored: **Full path**, **Relative path** or **No path**. |
| **Rotation** | The angle, or **Specify On-screen**. |
| **Block Unit** | The unit of the attached drawing and the scale factor that converts it to this drawing's units. |
| **Show Details** | Shows where the file was found and the path that will be saved. |

## Options
| Option | What it does |
|---|---|
| **Scale** (`S`), **X**, **Y**, **Z** | Fix the scale (all axes, or one axis) before you pick the insertion point. |
| **Rotate** (`R`) | Fixes the rotation angle before you pick the insertion point. |
| **PScale** (`PS`), **PX**, **PY**, **PZ**, **PRotate** | Change only the preview scale or rotation while you place the reference. |
| **Corner** / **XYZ** | At the scale prompt: set the scale by an opposite corner, or by X, Y and Z factors. |

## Notes
- The insertion point boxes take lengths with unit names and arithmetic (`2m+45cm`), the scale boxes factors (`=1/50`, no unit names), and the rotation an angle in the drawing's angle unit unless a unit is named (`100g`). A box whose text does not read has a red edge; rest the pointer on it to see why.
- `XATTACH <file>` skips the file dialog and opens the settings for that file.
- When [`FILEDIA`](FILEDIA-System-Variable) is 0, the command asks `-XREF  Enter name of file to attach:` on the command line instead.
- The reference definition and its insertion are one undo step.
- A typed scale takes arithmetic (`=1/50`) but no unit names; see [Typing numbers](Precision-Drawing#typing-numbers).
