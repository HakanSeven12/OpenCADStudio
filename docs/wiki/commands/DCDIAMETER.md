---
summary: Adds a dimensional constraint for the diameter of a circle or arc.
related: DCRADIUS, DIMCONSTRAINT, PARAMETERS
ribbon: Parametric tab › Dimensional panel
---

## Usage
1. Select an arc or circle.
2. Specify the dimension line location.
3. Enter the value, or a name and value such as `dia1=20`. Press Enter to keep the measured value shown in brackets.

The arc or circle changes to match the value you enter.

## Notes
- The value can be a number, an expression, or the name of an existing parameter.
- The new constraint uses the current constraint form, dynamic or annotational. Change it with [`DCFORM`](DCFORM-Command) or [`CCONSTRAINTFORM`](CCONSTRAINTFORM-System-Variable).
- The value takes units, for example `2m` or `5'-9 1/2"`, and is saved as a number in the drawing's unit, as [`PARAMETERS`](PARAMETERS-Command) describes. An angle is refused.
- The default in angle brackets and the value on the constraint use the drawing's length format ([`LUNITS`](LUNITS-System-Variable), [`LUPREC`](LUPREC-System-Variable)).
