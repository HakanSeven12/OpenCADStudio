# Selecting Objects

Most editing commands work on a set of selected objects. You can select first and then start the command, or start the command and select when it asks `Select objects`. Press Enter to finish selecting.

## Picking and windows

| Action | Selects |
|---|---|
| Click an object | That object. Click more to add them. |
| **Shift**+click a selected object | Removes it from the selection. |
| Click empty space, move **right**, click | A **window**: objects entirely inside the rectangle. |
| Click empty space, move **left**, click | A **crossing** window: objects inside it or crossing its edge. |
| Press and drag in empty space | A **lasso** around the objects. Dragging right or left gives window or crossing behaviour, as with the rectangle. |
| **Ctrl+A** | Everything in the current space, except objects on layers that are off or frozen. While a command asks you to select objects, it adds them to that command's selection. |
| **Esc** | Clears the selection. |

Set `PICKDRAG` to choose the gesture. `PICKAUTO 1` with `PICKDRAG 2` gives classic two-click windows. Hold the button and press Space during a lasso to cycle through Window, Crossing and Fence. With `PICKADD` set to 0 (**Options › Selection › Use Shift to add to selection**), a click replaces the selection instead of adding to it; Shift then adds.

On macOS and Windows, a click on the drawing while another application is in front only brings Open CAD Studio to the front. It selects nothing, starts no window and answers no prompt; the next click works as usual.

Objects on locked layers can be seen and snapped to, but not selected.

## Selection methods at the prompt

When a command asks you to select objects, you can also type one of these:

| Type | Method |
|---|---|
| `W` | Window |
| `C` | Crossing |
| `BOX` | Window or crossing, depending on the direction |
| `ALL` | Every object |
| `L` | The last object drawn |
| `P` | The previous selection |
| `F` | Fence: objects crossed by a polyline you draw |
| `WP` | Window polygon: objects entirely inside a polygon |
| `CP` | Crossing polygon: objects inside or crossing a polygon |
| `G` | All objects of a named group |
| `N` | All members of a selection set saved by name |
| `R` / `A` | Remove mode / back to add mode |
| `U` | Undo the last selection step |
| `M` | Multiple picks before the objects are highlighted |
| `SI` | Single: the first pick or window ends the selection |
| `AU` | Auto: a pick on an object selects it, a pick in empty space starts a window |
| `SU` | Subobject: faces, edges and vertices of solids and meshes, segments and vertices of polylines |

## Overlapping objects

<img src="images/icons/status/selcycle.svg" width="20" alt=""> When objects lie on top of each other, turn on **Selection Cycling** (**Ctrl+W**). A click then lists the objects under the cursor, and you choose the one you want. Or press **Tab** before the click to highlight the next object under the cursor, and **Shift+Tab** to go back; the click picks the highlighted one. After the objects, **Tab** reaches the vertices near the cursor; the click then selects the object and picks up the grip of that vertex.

## Parts of objects

Hold **Ctrl** and click to pick a part instead of the whole object: a segment or vertex of a 2D or 3D polyline, or a face, edge or vertex of a solid, surface, region or mesh. The part under the cursor glows while Ctrl is held.

| Action | Picks |
|---|---|
| **Ctrl**+click a part | That part. Click more to add them, on other objects too. |
| **Ctrl**+click a picked part | Drops it again. |
| **Ctrl** with a window or crossing | The parts inside the rectangle (crossing: also those it touches). |
| **Ctrl** over overlapping parts, let go, then **Tab** | Steps through every part under the cursor, hidden ones too. **Shift+Tab** goes back; a click picks the one that glows. |
| **Ctrl**+click inside a closed area | The area, when closed areas are turned on. |

Choose the kinds to pick in the menu of **Selection Filtering** in the status bar, or with [`SELECTIONMODES`](SELECTIONMODES-System-Variable).

What you can do with picked parts:

- `MOVE` and `ROTATE` change just them, and `SCALE` and `MIRROR` those of polylines and meshes; the neighbours stretch. The edges and vertices of a solid move when it has flat faces and straight edges only; a face that would no longer be flat is split into triangles.
- `ERASE` deletes the picked faces of a solid or mesh, and the picked segments or vertices of a polyline.
- `PRESSPULL` starts with the picked faces and closed areas, `FILLETEDGE` and `CHAMFEREDGE` with the picked edges, `HATCH` and `BOUNDARY` with the picked closed areas.
- The color in **Properties** goes to the picked faces and edges of a solid, and the material to its picked faces (`ByLayer` gives them back the material of the solid).
- **Properties** lists how many parts of each kind are picked, their total length and area, and the ends, rise and slope of a single segment or edge.

## Selecting by property

<img src="images/icons/blocks/quick_select.svg" width="20" alt=""> **Quick Select** (`QSELECT`) selects every object that matches a condition: all circles on layer `HOLES`, every text with a height of 2.5, all blocks named `DOOR`. Pick the object type, a property, an operator and a value; the result count updates while you choose. You can add to the current selection or select from inside it. **Select** picks the objects found, or all their vertices, edges (segments of polylines too) or faces.

![Quick Select](images/screens/quick-select.png)

<img src="images/icons/status/filter.svg" width="20" alt=""> **Filter** (`FILTER`, `FI`) builds more complex conditions: several rules joined with AND and OR, grouped, saved under a name and reused. `FILTER <name>` applies a saved filter directly, which is handy in scripts.

`SELECTSIMILAR` selects all objects of the same type and the same properties as the ones you pick; `SELECTSIMILAR` › **Settings** chooses which properties have to match.

`SELHANDLES` selects objects by their handles, as a list typed at the command line.

## Groups

<img src="images/icons/group.svg" width="20" alt=""> `GROUP` (`G`) joins objects into a named group: picking one member selects them all. <img src="images/icons/ungroup.svg" width="20" alt=""> `UNGROUP` (`UG`) dissolves a group. Groups are saved in the drawing.

## Selection sets saved by name

`NAMEDSEL` saves the selected objects as a set under a name, in the drawing. Recall a set later to select its members again, or type `N` and the name at any "Select objects:" prompt. **Add** and **Remove** change the members of a set without saving it again. A set is not a group: its objects do not act as one object. The **Selection Sets** palette (`NAMEDSELOPEN`, Home tab › Groups panel) lists the sets and does all of this with buttons.

## Isolating and hiding

<img src="images/icons/status/isolate.svg" width="20" alt=""> `ISOLATEOBJECTS` hides everything except the selected objects; `HIDEOBJECTS` hides the selected ones; `UNISOLATEOBJECTS` shows everything again. Hidden objects are only hidden on screen: they are still in the drawing and still plot. To hide whole layers, see [Layers and Object Properties](Layers-and-Properties#layer-tools).
