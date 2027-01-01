# Customization

## Options

<img src="images/icons/options_tool.svg" width="24" alt=""> `OPTIONS` (`OP`, or **Cmd+,** on macOS) opens the program settings:

![Options](images/screens/options.png)


| Tab | What you set there |
|---|---|
| **General** | Interface language; shortcuts to plugins, keyboard shortcuts, command aliases and plot settings; the default save format. |
| **Files** | Where the program keeps its files: configuration, plot styles, plugins, autosave files, fonts, colour books, the support files folder and the default template for new drawings. |
| **Open and Save** | File associations for DWG and DXF, backups and automatic save. |
| **Display** | Colour theme, drawing area colours, cursor, grip colours. |
| **Drafting** | Drafting rotation, polar tracking increment, snap marker size, and the Drafting Settings. |
| **Modeling** | 3D display tools: the ViewCube and the UCS icon. |
| **Selection** | Pickbox and aperture size, selection modes (Shift to add, the picker for overlapping objects), visual effects. |
| **User Preferences** | Navigation style, mouse wheel and touchpad zoom, how typed numbers are read, text and dimension behaviour, the 3D mouse. |
| **Graphics** | The graphics backend and display quality. |

Settings are stored in the settings folder; see [Installation](Installation#where-your-settings-live).

## Command aliases

Aliases are the short names you can type instead of a command: `L` for `LINE`, `CO` for `COPY`. They are kept in a plain text file, `ocad.pgp`, in your settings folder. Each line is one alias:

```
L,      *LINE
CO,     *COPY
WALL,   *MLINE
```

<img src="images/icons/edit_aliases.svg" width="24" alt=""> `ALIASEDIT` edits the aliases in a table: add, change, remove, and **Import PGP…** to bring in an alias file from another CAD program. Imported aliases that point to commands that exist here replace the matching ones; the rest are kept. **Apply** saves and activates the changes.

When a new version of Open CAD Studio adds default aliases, they are added to your file at the next start. An alias you already have keeps its command.

## Keyboard shortcuts

`CUI` › **Keyboard shortcuts** gives keys to commands: drag a command to the keys, press the key, and **Apply**. The default shortcuts are listed in [Keyboard Shortcuts](Keyboard-Shortcuts).

## The ribbon and menus

<img src="images/icons/user_interface.svg" width="24" alt=""> `CUI` opens **Customize User Interface**. Its **Command List** holds each command once, with its name, macro, help and images: the toolbars, menus and your ribbon panels refer to it, so a change to a command shows everywhere it is used. On its **Ribbon** page you change the ribbon and build ribbon **panels** of your own, with rows, sub-panels, buttons in five styles, flyouts, lists and a slideout whose rows can have a title, see them in **Panel Preview**, and put them on **My Tools** or on tabs of your own. Workspaces choose which of your tabs show. Right-click a ribbon button and choose **Add to My Tools** to add its command to your panels. A command of your own can have a **Command name** to type it by, and a picture of your own; its macro (`^C^C_LINE;\;\;;`) types its entries one by one and waits at each `\` for your input.

Customization files (`.cui`) use the layout the established DWG programs share, so partial files written for them, `.cuix` files too, load with [`CUILOAD`](CUILOAD-Command), and the commands are filed in the same command groups. **Customization files** at the bottom left of the window loads or starts a partial file, exports your customizations or imports from another file, and **Manage changes** lists every change you made, to keep or put back.

Elsewhere:

- **Quick Access Toolbar**: the arrow at its end adds or removes commands.
- **Right-click menus**: **Customize…** at the bottom of the right-click menu opens [`CUI`](CUI-Command) on that menu, under **Shortcut Menus**: the menus with nothing selected, with a selection, while a command runs, on a grip, the Object Snap menu (<kbd>Shift</kbd>+right-click) and one per kind of object, edited like the menu bar's menus.
- **Properties of objects**: the **Properties** page of [`CUI`](CUI-Command) sets which properties Quick Properties and the tooltip on an object show, for each kind of object.

<img src="images/icons/cui_export.svg" width="24" alt=""> `CUIEXPORT` saves all your own customizations to a file, or your keyboard shortcuts alone to a `.txt` file, and <img src="images/icons/cui_import.svg" width="24" alt=""> `CUIIMPORT` lets you pick what to bring in from such a file, for example on another computer.

## Support files

The folder set under **Options › Files › Support files** is searched for:

- hatch patterns (`.pat`) — see [Hatches and Fills](Hatches-and-Fills#your-own-patterns);
- linetypes (`.lin`) — see [Layers and Object Properties](Layers-and-Properties#linetypes);
- fonts and shape files (`.shx`, `.ttf`).

Files there are used next to the built-in ones. New patterns and linetypes load the next time the program starts.

Your settings folder also has `patterns` and `linetypes` folders that work the same way.

## The status bar

The menu at the right end of the status bar chooses which buttons it shows. Some are hidden at first, such as Grid, Snap, Visual Style, View Direction, Lasso and Quad. Right-click a button for its settings.

## System variables

Many settings are system variables you can type at the command line: `PICKBOX 5`, `ZOOMFACTOR 60`, `OSMODE 4133`. Some are stored in the drawing, others in your settings. See [System Variables](System-Variables).

## Colour books

Colour books add named colours to the colour picker. One colour book is included; put more `.acb` files in the colour book folder (**Options › Files**).
