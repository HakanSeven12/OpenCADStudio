---
summary: Opens the text style manager, where you create, edit, copy, import and delete text styles and set the current one.
related: TEXT, MTEXT, RENAME, PURGE
ribbon: Annotate tab › Text panel; Home tab › Annotation panel (slide-out)
---

## Usage
1. Type `STYLE`, or pick **Text Style...** from the menu, or use the Text panel's dialog launcher on the ribbon.
2. Pick a style in the list. **Used in drawing** filters the list to styles that are in use. After a click in the list, the Up and Down arrow keys select the style above or below; they stop at the first and the last style. With a change that is not applied, the window asks first, as after a click.
3. Use the list buttons to make a new style, copy, delete, import styles from another drawing, or set the selected style current.
4. Edit the selected style:
   - **Font**: font file and **Font style**; **TrueType fonts only** narrows the list; **Use SHX Big Font** with a **Big Font file**.
   - **Size**: **Annotative**, and the **Fixed height** (or **Paper text height** for annotative styles). A height of 0 means the height is asked for when the text is placed.
   - **Effects**: **Upside down**, **Backward**, **Vertical**, **Width factor**, **Oblique angle**.
   - The height is a length in the drawing unit (`2cm`). The width factor takes arithmetic (`=3/2`), but not a unit name. The oblique angle is in degrees, whatever the angle unit of the drawing; an angle unit name converts (`50g`).
5. Check the **Preview** and the list of **Texts using this style**, then click **Apply**.

## Command-line form
`-STYLE` asks for each setting at the command line, which suits scripts:
1. `Enter name of text style or [?]` (`?` lists the styles). A new name creates a new style.
2. `Specify full font name or font filename (TTF or SHX)`. A name without an extension is taken as an `.shx` font.
3. `Specify height of text`
4. `Specify width factor`
5. `Specify obliquing angle`
6. `Display text backwards? [Yes/No]`
7. `Display text upside-down? [Yes/No]`
8. `Vertically? [Yes/No]` (asked only for shape fonts)

The style then becomes the current text style.

## Notes
- The text style lists on the ribbon and the Quick Access Toolbar set the current style. With texts selected, they show and set the style of those texts.
- Styles that come from an attached reference are read only.
- Before you apply, the manager shows how many properties and styles will change, and blocks Apply while a field has a bad value.
- In scripts, `STYLE` can also be followed by words: `STYLE LIST` (or `?`) lists the styles; `STYLE NEW <name>` creates one; `STYLE FONT <style> <font file>`, `STYLE WIDTH <style> <factor>` and `STYLE OBLIQUE <style> <degrees>` change one setting. The factor takes arithmetic (`=3/2`); the angle takes any angle unit (`50g`); see [Typing numbers](Precision-Drawing#typing-numbers).
- `-STYLE` shows its defaults, and its `?` list, in the drawing's units: the height uses the length format ([`LUNITS`](LUNITS-System-Variable), [`LUPREC`](LUPREC-System-Variable)), the obliquing angle uses the angle format ([`AUNITS`](AUNITS-System-Variable), [`AUPREC`](AUPREC-System-Variable)), and the width factor is a decimal number with [`LUPREC`](LUPREC-System-Variable) places.
