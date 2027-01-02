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

<img src="images/icons/user_interface.svg" width="24" alt=""> [`CUI`](CUI-Command) opens the Customize window, where you change the ribbon, toolbars, menus and more. Each page of it has a page here, with an example:

| Page | About |
|---|---|
| [Commands and images](Customize-Commands) | [Make a command of your own](Customize-Commands#make-a-command-of-your-own), the Command List, macros, icons |
| [Ribbon](Customize-Ribbon) | Tabs, panels and buttons |
| [Toolbars and menus](Customize-Toolbars-and-Menus) | Toolbars, menus and the Quick Access Toolbar |
| [Mouse and shortcut menus](Customize-Mouse-and-Shortcut-Menus) | Right-click menus, mouse buttons, double-clicks |
| [Properties of objects](Customize-Properties) | What Quick Properties and the tooltip on an object show |
| [Workspaces](Customize-Workspaces) | What a workspace shows and runs |
| [Files and sharing](Customize-Files) | Partial files, import and export, Manage changes, IDs |
| [LISP](Customize-LISP) | LISP files that load by themselves, and buttons for their commands |
| [`SHORTCUTS`](SHORTCUTS-Command) and [`ALIASEDIT`](ALIASEDIT-Command) | Keyboard shortcuts and command aliases |

Three quick ways in: right-click a ribbon button and choose **Add to My Tools** to put its command on a panel of your own, use the arrow at the end of the Quick Access Toolbar to add or remove commands, and choose **Customize…** at the bottom of a right-click menu to change that menu.

Customization files (`.cui`) use the layout the established DWG programs share, so partial files written for them, `.cuix` files too, load with [`CUILOAD`](CUILOAD-Command).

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
