# Navigating the Drawing

Moving around a drawing changes only what you see, never the drawing itself. Zoom and pan as often as you like, also in the middle of another command.

## Mouse

| Action | Result |
|---|---|
| Turn the wheel | Zoom in or out about the cursor. |
| Hold the middle button and drag | Pan. |
| Double-click the middle button | Zoom to the extents of the drawing. |
| Shift + middle button drag | Orbit the model in 3D. |

`ZOOMFACTOR` sets how far one notch of the wheel zooms; `ZOOMWHEEL` reverses the direction. **Options › User Preferences** has the same settings with a slider.

On a Mac trackpad, two fingers pan and a pinch zooms.

## Zoom

<img src="images/icons/zoom_ext.svg" width="20" alt=""> `ZOOM` (`Z`) changes the magnification. Its options:

| Option | Shows |
|---|---|
| **Window** (`W`) | The area inside a rectangle you drag. |
| **Extents** (`E`) | Everything in the drawing, as large as it fits. |
| **All** (`A`) | The drawing limits or the extents, whichever is larger. |
| **Previous** (`P`) | The view before the last zoom or pan. Use it again to go back further. |
| **Next** (`N`) | Forward again after **Previous**. |
| **Object** (`O`) | The objects you select. |
| **Dynamic** (`D`) | A view box you move and size over the whole drawing. |
| **In** / **Out** | Twice or half the current magnification. |
| a number | A scale factor: `2` doubles, `0.5` halves. |

The **View** tab and the navigation bar have buttons for <img src="images/icons/zoom_window.svg" width="20" alt=""> Window, <img src="images/icons/zoom_ext.svg" width="20" alt=""> Extents, <img src="images/icons/zoom_in.svg" width="20" alt=""> In and <img src="images/icons/zoom_out.svg" width="20" alt=""> Out.

## Pan

<img src="images/icons/pan.svg" width="20" alt=""> `PAN` (`P`) moves the view with the left mouse button until you press Esc. The middle button does the same at any time.

## Orbit and 3D views

<img src="images/icons/orbit.svg" width="20" alt=""> `3DORBIT` (`3O`) turns the view around the model. Shift with the middle button does the same without starting a command.

The <img src="images/icons/viewcube.svg" width="20" alt=""> **ViewCube** in the corner of the drawing shows which way you are looking. Click a face, edge or corner to look from there; drag it to orbit. `NAVVCUBE` shows or hides it. The cube turns with the current UCS; [`NAVVCUBEORIENT`](NAVVCUBEORIENT-System-Variable) 0 keeps it to the world directions, also while you sketch on another plane.

Preset views are on the **View** tab:

| | View |
|---|---|
| <img src="images/icons/view_top.svg" width="20" alt=""> | Top (plan) |
| <img src="images/icons/view_front.svg" width="20" alt=""> | Front |
| <img src="images/icons/view_right.svg" width="20" alt=""> | Right |
| <img src="images/icons/view_iso.svg" width="20" alt=""> | Isometric |

`PLAN` returns to the plan view of the current UCS. <img src="images/icons/persp.svg" width="20" alt=""> `PERSPECTIVE` switches between parallel and perspective projection.

## Visual styles

`VSCURRENT` (or the **Visual Styles** list on the View tab) sets how 3D objects are drawn:

| | Style |
|---|---|
| <img src="images/icons/wireframe.svg" width="20" alt=""> | Wireframe: edges only. |
| <img src="images/icons/hidden.svg" width="20" alt=""> | Hidden: edges, with hidden ones removed. |
| <img src="images/icons/solid.svg" width="20" alt=""> | Shaded, Realistic, Conceptual: shaded faces. |
| <img src="images/icons/xray.svg" width="20" alt=""> | X-ray: see-through faces. |

## Named views

<img src="images/icons/vports_named.svg" width="20" alt=""> `VIEW` (`V`) saves the current view under a name and restores it later. Named views are kept in the drawing, so the next person who opens it can use them too.

## Model viewports

`VPORTS` divides the drawing area into several viewports, each with its own view, for example a plan, a front view and an isometric side by side. The **Model Viewports** panel on the View tab has the common arrangements:

<img src="images/icons/vports_single.svg" width="20" alt=""> One · <img src="images/icons/vports_2v.svg" width="20" alt=""> Two vertical · <img src="images/icons/vports_2h.svg" width="20" alt=""> Two horizontal · <img src="images/icons/vports_3r.svg" width="20" alt=""> Three · <img src="images/icons/vports_4.svg" width="20" alt=""> Four

<img src="images/icons/tile_horiz.svg" width="20" alt=""> `HORIZONTAL` and <img src="images/icons/tile_vert.svg" width="20" alt=""> `VERTICAL` split the view into two viewports in one step.

Click in a viewport to make it current; **Ctrl+R** moves to the next one. <img src="images/icons/vports_join.svg" width="20" alt=""> `VPJOIN` goes back to a single viewport.

Viewports on sheets are a different thing; see [Layouts and Viewports](Layouts-and-Viewports).

## 3D mouse

A 3D mouse (6-axis navigation device) works through its vendor driver: 3DxWare on Windows and macOS, spacenavd on Linux. Pick its mode in the SpaceMouse menu in the status bar, or under **Options › User Preferences** (`SPACEMOUSE`):

- **3D:** the cap pans, zooms and orbits model views.
- **2D:** push or tilt the cap to pan, and lift or press it to zoom. Twist does nothing. Turn **Zoom with lift and press in 2D** off if you only want to pan.

On a paper sheet, and in model space while the 2D lock is on, the cap works in 2D, whatever mode you picked.

The SpaceMouse menu in the status bar shows what the cap does now. If you picked 3D and the view cannot turn, it gives the reason: **2D (paper)** or **2D (locked)**.

On Windows and macOS, assign the buttons in the 3Dconnexion settings, which that menu opens. The axis settings there apply to 3D views and, on macOS, to panning and zooming too. On macOS, add the app itself (`OpenCADStudio.app`) to these settings, not a file inside it.

## 2D lock

If you draw only in 2D, lock the model view to the drafting plane: click the lock in the lower-right corner of the ViewCube, or set [`PLANLOCK`](PLANLOCK-System-Variable) to 1. The view stays a plan view. An orbit gesture of the mouse pans instead, and a 3D mouse only pans and zooms. Picking **3D** for the 3D mouse turns the lock off. A command or a ViewCube click that would tilt the view asks first: allow it once, or unlock.

The lock is limited to model space, and each drawing has its own. In a split model view, each view has its own lock, so you can keep one view flat and turn another. The lock does nothing on a paper sheet or inside a viewport.

## Several drawings

Each open drawing has a tab above the drawing area. **Ctrl+Tab** and **Ctrl+Shift+Tab** move between them.

## Redraw and regenerate

`REGEN` (`RE`) rebuilds the display of the current viewport from the drawing data, and `REGENALL` does it for all viewports. You rarely need them: the display updates on its own.
