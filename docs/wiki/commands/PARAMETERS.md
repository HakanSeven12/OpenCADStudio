---
summary: Opens the Parameters Manager, where you create and edit named parameters and their formulas.
related: PARAMETERSCLOSE, DCLINEAR, DELCONSTRAINT, PROPERTIES
ribbon: Parametric tab › Manage panel; Block Editor tab › Action Parameters panel
---

## Usage
1. Run the command. The Named Parameters dialog opens.
2. Click **+ Add parameter** to add a row. Type a name and a formula, for example `hole_dia = 12` or `hole_spacing = 2 * hole_dia + 1.5`.
3. The **Value** column shows the result and **Used by** shows which constraints and how many object properties use the parameter.
4. Click **Save** to apply the changes, solve the constraints again and close the dialog. **Apply** does the same and keeps the dialog open. **Cancel** closes the dialog and discards the edits that were not applied.

## Command-line form
`-PARAMETERS` works on the command line, so it suits scripts. One run does one operation.
1. Enter a parameter option [New/Edit/Rename/Delete/?].
2. **New** (`N`): Enter name for new user parameter, then Enter expression.
3. **Edit** (`E`): Enter parameter name. The old expression and value are shown; then Enter expression.
4. **Rename** (`R`): Enter old parameter name, then Enter new parameter name.
5. **Delete** (`D`): Enter parameter name to delete.
6. **?**: lists every parameter with its expression and value.

## Notes
- A row with a formula error, a circular reference, a name that is not defined or a duplicate name shows the error. **Save** and **Apply** then change nothing, and the dialog stays open until you correct the row. A parameter that already had no value when the dialog opened does not stop the other rows.
- A formula takes units, as every number entry does: `2m`, `3/4in`, `5'-9 1/2"`, `45d30'`. When you enter the formula, each number with a unit becomes a plain number in the drawing's unit, and an angle becomes degrees: in a millimetre drawing `2m + gap` is saved as `2000 + gap`. So other programs can read the formula, and a later change of [`INSUNITS`](INSUNITS-System-Variable) does not change its value.
- A unit name counts only directly after a number. `2*m` uses the parameter `m`; `2m` is two metres.
- A parameter that sets a distance, a radius, a diameter or a text size, directly or through another formula, shows its value in the drawing's length format ([`LUNITS`](LUNITS-System-Variable), [`LUPREC`](LUPREC-System-Variable)), and refuses an angle. A parameter that sets an angle uses the angle format ([`AUNITS`](AUNITS-System-Variable)), and refuses a length. Any other parameter shows a plain number.
- In the Block Editor, PARAMETERS opens or closes the docked Parameters Manager for the block's parameters instead of the dialog.

A drawing parameter can drive the arrow size or text height of selected dimensions and the height of non-annotative multiline text. Enter the parameter name in the corresponding PROPERTIES row. To delete an in-use parameter, first replace its linked properties with numbers, or clear the linked dimension overrides.
