---
summary: Makes layout viewports follow a named view template, which sets their layers and, if you like, their scale.
related: LAYERSTATE, VPLAYER, SYNCPVIEWPORTS, VPAREAS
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

The drawing changes when you choose **Apply**, in one undo step for all the viewports. **Close** without **Apply** drops the changes. Close the window before you use Undo.

## Options
Put a name with spaces in quotes.

| Line | What it does |
|---|---|
| `VIEWTEMPLATE LIST` | Lists the templates, with their rules, scale, viewports and exceptions. |
| `VIEWTEMPLATE FROMSTATE state name` | Makes a template from a layer state. Without a name it takes the name of the state. |
| `VIEWTEMPLATE SCALE name 1:50` | Sets the scale of the template, and of the viewports that follow it. `NONE` leaves their scale free. |
| `VIEWTEMPLATE LINK name` | Makes the viewports follow the template, and says how many of their settings it replaced. |
| `VIEWTEMPLATE UNLINK` | Ends the link. The viewports stay as they look. |
| `VIEWTEMPLATE UPDATE name` | Applies the template again, also to layers added since. Without a name it updates every template. |
| `VIEWTEMPLATE RESET` | Takes the viewports back to their template, and so ends their exceptions. |
| `VIEWTEMPLATE DELETE name` | Removes the template. Its viewports stay as they look. |

**LINK**, **UNLINK** and **RESET** work on the viewport you are in, or else on the selected viewports.

## Exceptions
A viewport may differ from its template. Change a layer in it, with [`VPLAYER`](VPLAYER-Command), the Layer Manager or any other command, and that setting is an *exception*: an update leaves it alone, and the viewport follows the template in all else. **RESET** ends the exceptions.

The scale works the same way: a viewport with another scale than its template keeps it. A zoom inside a viewport changes its scale too, so lock the viewports that must keep to the template. The template itself still sets the scale of a locked viewport.

At the first **LINK**, the template replaces what its rules set. Layer settings of the viewport that no rule speaks of stay, as exceptions.

## Notes
- The layers are frozen and coloured in the viewports only, as `VPLAYER` does it. The layers themselves do not change, and other programs show the viewports as they are.
- A layer that is off or frozen in the whole drawing stays hidden in every viewport.
- A copied viewport or layout follows the template too, with the same exceptions. A viewport pasted into another drawing loses the link.
- The annotation scale of a viewport follows the scale of the template.
- Templates are saved in the drawing. Each step can be undone at once, for all its viewports.
