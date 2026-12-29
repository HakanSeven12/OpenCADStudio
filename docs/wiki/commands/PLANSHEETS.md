---
summary: Splits a plan too large for one sheet over several layouts, at any paper size and any scale, with one locked viewport on each, match lines, "continued on" labels and a key plan.
related: VIEWTEMPLATE, MVIEW, LAYOUT, PAGESETUP, VPSCALE, PUBLISH, SECTIONSHEETS
ribbon: Output tab › Plot panel; Layout tab › Plot panel
---

## Usage
1. In model space, run `PLANSHEETS`, or click **Plan Sheets** in the **Plot** panel of the **Output** tab. A window opens.
2. Click **Pick area** and pick two corners around the plan. The window comes back.
3. Choose a paper of the list, or type any width and height. **Turn** changes between landscape and portrait.
4. Choose a scale of the list or type any ratio (`1:75`, `1:73.5`, `2:1`, `1/4"=1'-0"`).
5. Set the margins and the overlap. A margin is the space between an edge of the paper and the viewport. Each side has its own, so you can leave room for a title block along one edge. The overlap is how much of the plan two neighbouring sheets both show, measured on the paper.
6. If the drawing has view templates, you can choose one for the viewports.
7. If a plugin offers title blocks, you can choose one for the sheets.
8. The window shows the number of sheets, or what is missing. Click **Create**.

The number of sheets follows from the paper and the scale. The layouts are named after the set: `Plan 01`, `Plan 02` and so on, along the top row from the left, then the next row. The sheets are centred on the plan area.

To change a set, choose it at the top of the window, edit the values and click **Change**.

## View template
The viewports follow the template you choose, as with [`VIEWTEMPLATE`](VIEWTEMPLATE-Command).

- When you choose a template with a scale, the window takes that scale. You can type another one. The scale of the set goes before the scale of the template, because the sheets fit together at that scale only.
- If you give one viewport another template, **Change** keeps it until you choose another template for the set.

## Title block
Open CAD Studio draws no title block itself. A plugin that has title blocks can offer them here. The window then has a **Title block** list with the ones that fit the paper.

- When you choose a title block, the window takes its margins, so the viewports stay clear of it. You can type other margins.
- After you choose another paper, the plugin is asked again. A title block that does not fit the new paper is left out, and the margins stay. It comes back with a paper it fits.
- The plugin adds the title block to each sheet after the sheets are made. **Change** calls the plugin again, so new sheets get the title block too.
- When the plugin of a set is not loaded, the window says so. The set keeps its title block for the next time.
- When the plugin cannot add the title blocks, the sheets stay and the command line gives the reason.
- One UNDO takes back the sheets and their title blocks.

## With prompts
`-PLANSHEETS` asks for the same values on the command line, for scripts. It has no prompt for the view template and the title block: a new set gets none, and a changed set keeps the ones it has.

1. In model space, pick two corners around the plan.
2. Enter the paper size. Type the width and the height (`420,297`, `24in,36in`), a paper name (`A1`, `ANSI D (22.00 x 34.00 Inches)`), or the name of a layout to use its page.
3. Enter the scale. Choose one of the list or type any ratio (`1:75`, `1:73.5`, `2:1`, `1/4"=1'-0"`).
4. Enter the margin between the edge of the paper and the viewport. One value (`10`) is for all sides. Four values with commas (`20,10,10,60`) are for the left, right, top and bottom side.
5. Enter the overlap: how much of the plan two neighbouring sheets both show, measured on the paper.
6. The prompt shows the number of sheets, and the drawing shows their outlines. Enter a name for the set.

| Option | What it does |
|---|---|
| **Change** (`C`) | At the first prompt, when the drawing has a set. Choose the set, then answer the same prompts for its plan area. Enter keeps a value. |
| **Turn** (`T`) | At the paper prompt. Changes the paper between landscape and portrait. A paper name typed after it is turned the same way. |

## Match lines
Where a neighbouring sheet goes on, a sheet has a match line and a label, such as `Continued on Plan 02`. The line is in the middle of the overlap, so both sheets mark the same line of the plan.

- The label reads the name of the other layout as a field. After you rename a layout, `REGEN` shows the new name.
- The lines are on layer `PLAN-SHEET-LINES` and the labels on `PLAN-SHEET-TEXT`. Turn a layer off to hide them, or change its colour, linetype and lineweight. The command does not change a layer that is in the drawing.
- The label is outside the line. When the margin on that side and half the overlap together are less than 6 mm, it is inside.
- With an overlap of less than 12 mm, a label can reach into the margin, by up to 6 mm without an overlap. Leave that much more room beside a title block.

## Key plan
In the upper right corner of its viewport, each sheet has a small plan of all sheets of the set. A thick frame marks the sheet you are on.

- The key plan is one block on each sheet. You can move, scale or turn it.
- The names of the layouts are fields. After you rename a layout, `REGEN` shows the new name. When the names are too long for their cells, the key plan has no names.
- It takes at most a quarter of the width and of the height of the viewport. Sheets that would be smaller than 1 mm on it, such as those of a very long row, get no key plan.
- It is on layer `PLAN-SHEET-KEY`. Turn the layer off to hide it.

A set of one sheet has no match lines and no key plan.

## Changing a set
- The sheets do not change until you use **Change**.
- **Change** moves the viewports it made and changes their size and scale. Their frozen layers and layer overrides stay, and so do your title blocks and notes.
- **Change** draws the match lines and labels of the set again. A change you made to one of them is lost, and one you erased comes back.
- **Change** updates the key plans. One you moved, scaled or turned keeps that, unless its place is no longer on the paper. One you erased comes back.
- You can rename the layouts. The set still knows them.
- A layout the set no longer needs is removed when nothing else is on it. A layout with other objects stays without its viewport, and the command line names it.

## Notes
- One UNDO takes back the whole run.
- The paper sizes, margins and overlap are in the unit of the paper: millimetres for ISO and JIS sizes, inches for ANSI, ARCH, Letter and the like, whatever the units of the drawing. A paper size of your own uses the unit you type with it (`24in,36in`); without one it stays in the unit of the paper before.
- When you choose a paper in the other unit, the margins and the overlap keep their length. In a new set, the usual 10 mm becomes half an inch, and back.
- A unit name converts any of these distances (`15mm`, `0.5in`).
- In a turned plan view (`DVIEW` Twist, or a rotated UCS) the sheets are turned the same way.
- At a scale that is not in the scale list, annotative objects use the nearest scale of the list.
- A page setup you changed on a sheet stays when the paper size stays the same.
- At most 500 sheets a run.
- To print all sheets into one PDF, use [`PUBLISH`](PUBLISH-Command) or [`PRINTALL`](PRINTALL-Command).
