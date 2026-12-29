---
summary: Opens the table style manager, where you create, edit, rename and delete table styles.
related: TABLE, CTABLESTYLE, STYLE
ribbon: Annotate tab › Tables panel; Home tab › Annotation panel (slide-out)
---

## Usage
1. Type `TABLESTYLE`, or use the Table Style button on the ribbon.
2. Pick a style in the list. **Used in drawing** filters the list to styles that tables use. After a click in the list, the Up and Down arrow keys select the style above or below; they stop at the first and the last style.
3. Use **New from this**, **Rename** or **Delete** to manage styles.
4. Edit the selected style on four pages:
   - **General**: **Description**, **Annotative**, the **Starting table** (**Select table…** picks a table in the drawing that new tables start from; **Remove** clears it), **Table direction**, and whether to suppress the title or header row.
   - **Cell Properties**: for the chosen cell style (**Title**, **Header**, **Data**), the fill color, alignment, format, data type, margins and **Merge cells on row/column creation**.
   - **Cell Text**: text style, text height, text color and text angle.
   - **Cell Borders**: lineweight, linetype, color, and double lines with spacing, for each edge.
5. A preview shows the result.

## Notes
- The text height and the margins of a cell style are lengths in the drawing unit (`2cm`, `=3/2`). The text angle is in degrees, whatever the angle unit of the drawing; an angle unit name converts (`100g`). A box whose text does not read shows a red edge; put the pointer on it to see the reason.
- `TABLESTYLE` can also take words after it in scripts:
  - `TABLESTYLE LIST` (or `?`) lists the table styles and their margins.
  - `TABLESTYLE NEW <name>` creates a style.
  - `TABLESTYLE SET <name>` makes a style current.
