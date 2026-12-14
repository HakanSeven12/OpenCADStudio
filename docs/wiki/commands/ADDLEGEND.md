---
summary: Places a legend of the linetypes and blocks model space draws with, each with a sample and its name.
related: SURVEYLABEL, SURVEYSYMBOLS, TOPOGRID, LINETYPE
---

## Usage
1. Specify the top left corner of the legend.

A script can give it on one line: `ADDLEGEND 0,100`.

## Notes
- Every linetype an object in model space draws with gets a row: a sample line in that linetype and the linetype's name, with the words of its description when they say more than the name (the drawn pattern after them is left out). An object drawn ByLayer counts with its layer's linetype; Continuous is left out.
- Every block inserted in model space gets a row with a sample of the block scaled to fit the row, and its name with the block's description when it has one. Anonymous blocks and external references are left out.
- The legend follows the current text size (TEXTSIZE) times the current annotation scale. It is made of ordinary objects on the current layer and does not update when the drawing changes.
- The bundled linetype catalog has survey linetypes (SURVEY_BOUNDARY, SURVEY_FENCE, SURVEY_WALL, SURVEY_POWER, SURVEY_WATER, SURVEY_SEWER, SURVEY_TELECOM, SURVEY_GAS); load them from the Linetype Manager.
