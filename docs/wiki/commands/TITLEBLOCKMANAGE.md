---
summary: Edits the title blocks of all sheets in one window, with shared values, values of each sheet, revisions and a check of the scales.
related: TITLEBLOCK, TITLEBLOCKPLACE, ATTEDIT, FIELD, LAYOUT
---

## Usage
Run `TITLEBLOCKMANAGE`, or click **Manage Title Blocks** in the **Title Blocks** group of the **View** tab. The window has three pages.

| Page | What you do there |
|---|---|
| **Same on every sheet** | Change a value once, such as the project. All sheets show it. |
| **Sheets** | Change the values of each sheet, and check the scales. |
| **Revisions** | Add a revision to the sheets you mark. |

**Save** writes the changes of the first two pages in one step.

## Revisions
Enter the revision, the date, the description and the initials, mark the sheets, and click **Add the revision**. The new one goes above the others in the table. When a table is full, its oldest revision is removed. The window shows which one before you add.

## Scales
A cell with the scale of the sheet follows the viewport. It can still be wrong, for example after the scale of one of several viewports changed. The **Sheets** page shows such sheets with the scale they show and the scale they have. **Correct the scales** makes them right.

| The sheet has | The cell shows |
|---|---|
| One scale | That scale, such as `1:50` |
| Viewports with different scales | `As noted` |
| No viewport | `NTS` |

## Design
**Change the design of** opens the title block in the [`TITLEBLOCK`](TITLEBLOCK-Command) wizard. All its sheets follow and keep their values. Save the values you typed first.

## Notes
- The window shows the title blocks made with `TITLEBLOCK`. For other blocks with attributes, use [`ATTEDIT`](ATTEDIT-Command).
- Each action is one step for UNDO.
