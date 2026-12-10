---
summary: Attaches a DWG or DXF drawing or an IFC floor plan as an external reference.
related: XREF, ATTACH, XCLIP, XOPEN, XRELOAD, EXTERNALREFERENCES
ribbon: Insert tab › Reference panel (Attach XREF)
---

## Usage
1. Run `XATTACH`. In the file dialog, choose a DWG, DXF, backup drawing or IFC file.
2. In the Attach External Reference dialog, check the settings and click **OK**.
3. Answer the prompts for every value marked **Specify On-screen**:
   - `Specify insertion point or [Scale/X/Y/Z/Rotate/PScale/PX/PY/PZ/PRotate]:`
   - `Enter X scale factor, specify opposite corner, or [Corner/XYZ] <1>:` and `Enter Y scale factor <use X scale factor>:`
   - `Specify rotation angle <0>:`

For an IFC file, choose the storey, cut height and viewing depth in the **IFC Floor Plan** dialog, then click **Attach**. The cut height and the viewing depth are lengths in the drawing unit (`120cm`); a box whose text does not read shows a red edge. The floor plan uses the `IFC-CUT`, `IFC-PROJECTION` and `IFC-TERRAIN` layers. OCS saves the source path and the floor plan settings in the host DWG or DXF. It regenerates the plan from the IFC when you reopen the drawing or run `XRELOAD`.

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
