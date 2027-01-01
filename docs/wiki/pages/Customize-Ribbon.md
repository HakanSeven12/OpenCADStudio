# Customize: Ribbon

Part of the Customize window, opened with [`CUI`](CUI-Command). On the **Ribbon** page you change the tabs and panels of the ribbon and build your own.

![The Ribbon page with a panel picked](images/screens/customize-ribbon.png)

## Example: a tab with your own panel
1. Open [`CUI`](CUI-Command) and choose **Ribbon**.
2. Right-click **Panels**, choose **New panel** and type a name, such as `Daily`.
3. Search `LINE` in the **Command List** and drag **Line** into the panel's row. Add other commands the same way.
4. Pick a button in the tree and set its **Button Style**, such as *Large with text (vertical)*. **Panel Preview** shows the panel as it will look.
5. Right-click **Tabs**, choose **New tab** and type a name. Pick the tab, and drag `Daily` onto it from the list on the right.
6. Choose **Apply**. The tab is on the ribbon, in the workspace you use.

To add one command quickly, right-click a button of the ribbon and choose **Add to My Tools**.

## Tabs, panels and buttons
The ribbon's tabs and panels come from the main customization file, like the toolbars and menus. On the **Ribbon** page you change them and build your own:

- **Panels**: right-click **Panels** and choose **New panel**. A panel has its **Panel Dialog Box Launcher**, a **Row** and the **‹SLIDEOUT›** line. Drag commands from the right into a row, or right-click a row for **Add command button…**, **Add split button…** and **Add toggle button…**, which pick the command in the Add tool dialog (an available tool, or a new one). Right-click a command in a split button's list for **Add command…**, which goes after it. Right-click **Panel Dialog Box Launcher** and choose **Pick launcher command…** for what the ↘ in the panel title runs, or drop a command on it; **Remove** takes it away. The same menu has **Add row** (after the picked row), **Add sub-panel** (rows stacked beside the other items of a row), a control or a separator, **Copy**, **Paste**, **Move up**, **Move down** and **Delete**. Drag an item to move it, also into a sub-panel. A row folds shut by its caret and is dragged to another place, before another row or onto another panel. Rows below the ‹SLIDEOUT› line show only when the panel is opened from its title; drag a row past the line to put it there. Such a row can have a title.
- **Tabs**: right-click **Tabs** and choose **New tab**, then pick the tab: the column on the right lists all panels, with a search box. Drag a panel onto the tab, or double-click it; the **+** above the list makes a new panel. You can also right-click the tab and choose **Add panel…**, or **Copy** a panel and **Paste** it on the tab. **Duplicate** makes a copy of the tab with the same panels: a change to one of those panels shows on both tabs. Right-click a panel on a tab for **Add panel…** (after it), **Duplicate** (a copy of the panel, after it), **Move up**, **Move down** and **Remove**. **My Tools** comes with OCS. A tab without panels does not show; a new tab is added to the workspace in use. Right-click a tab of the ribbon itself and choose **Customize…** to open the window on that tab; anywhere else on the ribbon it opens on the tab on show.
- **Labels and titles**: a tab and a panel have a **Label**, the text the ribbon shows, and a **Title**, the name the tree shows. The panels that come with OCS are titled after their tab (*Home 2D - Modify*, *Annotate - Text*) and the tabs shown for a state start with *Contextual*.
- **Tabs and panels that come with OCS** are listed with the main file's and change like your own. A changed one is kept in your customization file; right-click it and choose **Revert** to put it back as it comes with OCS. **Delete** takes a panel off every tab and a tab out of every workspace; **Manage changes** puts it back where it was. My Tools and the tabs that show by themselves, such as **Text editor**, cannot be deleted. **Duplicate** or **Copy** one to start a panel of your own from it.
- **Contextual Tab States**, after Tabs and Panels, lists **Text editor**, **Table cell**, **Block editor**, **Hatch**, **Image selected** and **Layout** with the tabs that show only while you edit multiline text, pick table cells, edit a block, make or edit a hatch, have only images selected, or are on a layout. Right-click a state, or a tab under it, and choose **Add ribbon tab…** to pick one more tab, or pick a state to list all tabs on the right, and drag or double-click one to add it there; right-click a tab under a state and choose **Remove** to take it off. A tab on no state shows all the time.

The picked panel shows in **Panel Preview** as the ribbon draws it, its slideout open. A panel or button you pick in the tree comes into view there, also when the tab is wider than the window. While you drag a row or a command the pointer is a grabbing hand, and shows where it can't be let go. Double-click a panel on a tab to open it under **Panels**, also while Panels is folded shut. **‹ Back to** with the name of the tab, under the page's title, goes back to the tab, and folds the panel shut again if it was before.

| Element | Properties |
|---|---|
| Panel | Label, Title, KeyTip (shown on its folded button), Used in (the tabs it is on) |
| Panel on a tab | Collapse: *Automatic*, *Never collapse* (it stays full size when the ribbon narrows) or *Collapse last* (after the automatic ones); the panel's Label, Title and KeyTip are shown, changed under Panels |
| Contextual Tab State | Its tabs, in order |
| Panel Dialog Box Launcher | The command the ↘ in the panel title runs (**…** picks it), KeyTip |
| Button | Button Style, its own Label (empty: the command's name), KeyTip, then its command's properties; **…** by an image picks the command's picture |
| Toggle button | Diesel: the button is lit while the expression gives `!.`, as `$(if,$(getvar,GRIDMODE),!.)`; then as a button |
| Split button | Button Style, Title, KeyTip, Image (its own picture, from the built-in icons or a file; empty: its first tool's), Behavior. Its tools and separators are listed under it in the tree: drag tools onto it or between them, drag them to reorder, right-click to add a separator, move or delete one; pick one for its own properties |
| Control | Layer, Color, Linetype, Lineweight and the styles show their lists; the others are a button running their command |
| Tab | Label, Title, KeyTip, Used in (the workspaces that show it, and the contextual tab states it shows for) |

A double-click on a place under **Used in** opens it, as with a command.

**Button Style**: *Large with text (vertical)*, *Large with text (horizontal)*, *Small with text*, *Small without text* or *Large without text*. When the ribbon gets narrow, large buttons draw small, then the panel folds to one button that opens it.

**Behavior** of a split button, what its face does after a tool is picked from its list: *Follow the last pick* (the face becomes that tool), *Follow, keep its text* (it runs and shows that tool but keeps its own title, like **Circle ▾**), or *Keep the first tool*. A large split button lists its tools with large icons.

Your panels are drawn like the ribbon's own: the same buttons and lists, a slide-out that opens over the title, closes when the pointer leaves, and can be pinned from its footer. Text you type in a property takes effect when you press Enter, pick another row, or press Apply or OK.

Right-click a ribbon button and choose **Add to My Tools** to put its command on the last panel of My Tools (a panel is made when there is none); choose it again to take it off your panels. A command or list of a plugin goes there too, with the name and picture it has on the plugin's own tab; a list comes as the whole list. While the plugin is off, the button shows its command and is grey.
