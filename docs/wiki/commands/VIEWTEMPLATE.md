---
summary: Makes layout viewports follow a named view template, which sets their layers and, if you like, their scale.
related: LAYERSTATE, VPLAYER, SYNCPVIEWPORTS, VPAREAS
ribbon: Layout tab › Layout Viewports panel
---

## Usage
1. Set the layers of the drawing as the plan needs them, and save them with [`LAYERSTATE`](LAYERSTATE-Command), for example as `Electrical`. Then set the layers back.
2. Run `VIEWTEMPLATE FROMSTATE Electrical`. The template gets a rule for each layer that the state hides, or shows with another colour, linetype, lineweight or transparency than the layer has now.
3. On a layout, select the viewports and run `VIEWTEMPLATE LINK Electrical`.
4. To give them all the same scale, run `VIEWTEMPLATE SCALE Electrical 1:50`.

`VIEWTEMPLATE` alone, or **View Templates** on the Layout tab, opens the View Templates window.

## The View Templates window
The templates are on the left. **New** makes an empty one, and **From layer state…** makes one from a saved layer state. On the right are the name, the scale and the rules of the selected template.

A rule has a layer name or a pattern, such as `E-*` for every layer that starts with E-, and an action:

| Action | What it does in the viewports |
|---|---|
| **Freeze** | Hides the layers. |
| **Show** | Shows the layers, also where the viewport had them frozen. |
| **Override** | Gives the layers the colour, linetype, lineweight and transparency that you check. |

The rules work from top to bottom. Where two rules set the same thing for a layer, the lower one wins. **Up** and **Down** move a rule. Under the rules you see the layers of the selected rule, and which of them a lower rule takes over.

**Import…** brings the templates of another drawing into the window, see [Templates from another drawing](#templates-from-another-drawing).

The drawing changes when you choose **Apply**, in one undo step for all the viewports. **Close** without **Apply** drops the changes. Close the window before you use Undo.

## Templates from another drawing
Choose **Import…** in the window and pick a drawing or a drawing template. All its view templates come into the window, and the line at the bottom says how many are new, replaced or the same. Delete those you do not need, then choose **Apply**.

- A template with the name of one you have replaces its rules and its scale. The viewports that follow it stay linked and change with it at **Apply**.
- A linetype or a scale that your drawing lacks comes along. If your drawing has one of that name, it uses its own.
- A scale keeps its ratio on paper when the two drawings have different units.
- Layers do not come along. The rules match the layers of your drawing by name.

## Options
Put a name with spaces in quotes.

| Line | What it does |
|---|---|
| `VIEWTEMPLATE LIST` | Lists the templates, with their rules, scale, viewports and exceptions. |
| `VIEWTEMPLATE FROMSTATE state name` | Makes a template from a layer state. Without a name it takes the name of the state. |
| `VIEWTEMPLATE SCALE name 1:50` | Sets the scale of the template, and of the viewports that follow it. `NONE` leaves their scale free. |
| `VIEWTEMPLATE LINK name` | Makes the viewports follow the template, and says how many of their settings it replaced. |
| `VIEWTEMPLATE UNLINK` | Ends the link. The viewports stay as they look. |
| `VIEWTEMPLATE UPDATE name` | Applies the template again, also to the [new layers](#new-layers) that wait for it. Without a name it updates every template. |
| `VIEWTEMPLATE RESET` | Takes the viewports back to their template, and so ends their exceptions. |
| `VIEWTEMPLATE DELETE name` | Removes the template. Its viewports stay as they look. |

**LINK**, **UNLINK** and **RESET** work on the viewport you are in, or else on the selected viewports.

## New layers
A layer that you add follows the rules at once, in every viewport of the template. So does a layer that you rename, and the layers of a drawing that you attach or import. It is one step with the command that made the layer, and one undo takes both back. A layer that you make in the block editor follows when you save the block.

Opening a drawing never changes its viewports. An xref can have new layers by then, and the command line says how many of them match your rules. `VIEWTEMPLATE UPDATE` applies the rules to them. The same line comes when you save a drawing and another open drawing reads it again as an xref.

## Exceptions
A viewport may differ from its template. Change a layer in it, with [`VPLAYER`](VPLAYER-Command), the Layer Manager or any other command, and that setting is an *exception*: an update leaves it alone, and the viewport follows the template in all else. **RESET** ends the exceptions.

You see the exceptions in two places:

- **Properties**, with one or more viewports selected: **View template** shows the template and lets you pick another one, or **None** to end the link. **Template exceptions** is the number of settings that differ. The arrow beside it, **Back to template**, does the same as **RESET**. The rows are there when the drawing has a view template.
- **Layer Manager**, on a layout: a dot marks each exception in the columns of the viewport. Point at it to read which settings differ. Outside the viewport the dot on the colour also stands for the linetype, lineweight and transparency.

The scale works the same way: a viewport with another scale than its template keeps it. A zoom inside a viewport changes its scale too, so lock the viewports that must keep to the template. The template itself still sets the scale of a locked viewport.

At the first **LINK**, the template replaces what its rules set. Layer settings of the viewport that no rule speaks of stay, as exceptions.

## Notes
- The layers are frozen and coloured in the viewports only, as `VPLAYER` does it. The layers themselves do not change, and other programs show the viewports as they are.
- A pattern without `|` also matches the layers of xrefs: `E-*` matches `plan|E-LITE`. When you bind the xref, its layers stay as they look. They then have names such as `plan$0$E-LITE`, so change the pattern to `*$E-*` before the next update, or the update shows them again.
- A layer that is off or frozen in the whole drawing stays hidden in every viewport.
- A copied viewport or layout follows the template too, with the same exceptions. A viewport pasted into another drawing loses the link.
- The annotation scale of a viewport follows the scale of the template.
- Templates are saved in the drawing. Each step can be undone at once, for all its viewports.
- R12 files cannot store view templates. A save as an R12 DWG, or as a DXF with the version R12, asks first. To keep the templates, save in a newer version with [`SAVEAS`](SAVEAS-Command).
