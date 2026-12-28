---
summary: Gives any object properties of your own, such as a material, a weight or an order number, and keeps them in the drawing as property sets.
related: DATAEXTRACTION, DWGPROPS, ATTDEF
---

A property set is a named list of properties. You define it once per drawing, then attach it to the objects that need it. Each object keeps its own values. Drawings from architectural CAD programs hold property sets of the same kind, and those show here too.

## Usage
1. Run `PROPERTYSETDEFINE` and type a name for the set, for example `Parts`.
2. Type the name of a property, pick its type and give its default value. Repeat for each property, then press Enter to finish.
3. Select objects, run `PROPERTYSET`, choose **Attach** and type the name of the set.
4. Open the Properties palette. Each set of the selected objects has a section of its own; type or pick the values there.

With several objects selected, a value you type goes to all of them. *Varies* means that their values differ, and `Parts (2/5)` that two of the five selected objects have the set.

## Show a value in the drawing
A tag is a text beside an object that shows the value of one property.

1. Select the objects, run `PROPERTYSET` and choose **Tag**.
2. Type the name of the set, then the name of the property.

Each selected object that has the set gets a tag beside its upper right corner, in the current text style, text height and layer. When the value changes, the tag changes with it. A tag shows `?` when its object no longer has the property. Move a tag to a better place with `MOVE`. It then moves, copies and is erased together with its object.

All tags of one property use one block, such as `Parts Material Tag`. Edit that block with [`BEDIT`](BEDIT-Command) to give them a frame or other text. Keep the tag of its attribute, `PARTS:MATERIAL`: it names the value to show. Tags in drawings from architectural CAD programs work the same way.

## Property types

| Type | Holds |
|---|---|
| **Text** | Any text. |
| **Real** | A number with decimals. |
| **Integer** | A whole number. |
| **Yes-no** | Yes or No. |
| **Auto-number** | A whole number that goes up by one for each object the set is attached to. |

## Options

| Option | What it does |
|---|---|
| **Attach** | Attaches a set to the selected objects that do not have it. |
| **Detach** | Takes a set and its values off the selected objects. |
| **Set** | Writes one value to the selected objects. Useful in scripts. |
| **Tag** | Places a text that shows the value of a property beside each selected object. |
| **Define** | Makes a set, or adds properties to one the drawing has. The objects that have the set get the new properties with their default values. |
| **Remove** | Takes a property out of a set and off its objects. |
| **List** | Lists the sets of the drawing and their properties. |

## In a script
The answers can follow the command on one line. Put a name or a value with spaces in quotes. The objects are the selected ones.

| Line | What it does |
|---|---|
| `PROPERTYSETDEFINE Parts Material Text -- Weight Real 0 .` | Defines a set with two properties. The point ends the list. |
| `PROPERTYSET ATTACH Parts` | Attaches it. |
| `PROPERTYSET SET Parts Material "Stainless steel"` | Writes a value. |
| `PROPERTYSET TAG Parts Material` | Shows the value beside each object. |

## Notes
- [`DATAEXTRACTION`](DATAEXTRACTION-Command) offers the properties of each set under the name of the set, so they can go into a table or a file.
- A copied or pasted object has its own values. Pasted into another drawing, it brings the definition of the set along; if that drawing has a set of the same name, that one is used.
- Property sets need a drawing of version 2010 or later. Saving to another DWG version than the drawing's own leaves them out.
- Automatic properties, which the program that made the set works out from the object, are not shown.
- Each change is one undo step.
