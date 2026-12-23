---
summary: Gives dimensions an ISO 286 fit: a hole or shaft tolerance zone with its deviations worked out from each dimension's size.
related: DIMEDIT, DIMSTYLE, SURFSYM, WELDSYM
ribbon: Annotate tab › Symbols panel
---
## Usage
1. Select the dimensions. Linear, aligned, diameter and radius dimensions take a fit.
2. Type the fit:
   - a hole zone in capitals, such as `H7`, `G6`, `K7`, `JS8`;
   - a shaft zone in small letters, such as `g6`, `h7`, `k6`, `js6`;
   - a fit pair, such as `H7/g6`, which is written as it is;
   - **Clear** to take the fit off and show the measured value again.
   Enter takes `H7`.
3. For a single zone, choose what the dimension shows:

| Option | Example for `Ø25 H7` |
|---|---|
| **Zone** | `Ø25H7` |
| **Deviations** | `Ø25` with `+0.021` over `0` |
| **Both** | `Ø25H7` with `+0.021` over `0` (default) |
| **Limits** | `25.021` over `25.000` |

## Notes
- The deviations come from the ISO 286-1 tables for nominal sizes up to 500 mm, for the letters c, d, e, f, g, h, js, k, m, n, p, r, s, t and u (and the same hole letters), grades 1 to 18. The size is the dimension's measured length, read as millimetres.
- Each dimension gets the deviations of its own size, so one selection can hold several sizes.
- A dimension whose size has no value for the zone (above 500 mm, or a `t` zone at 24 mm and below) is left as it was, and the command line says how many.
- The fit is stored as the dimension's text override, so other programs show it too. In every mode but **Limits** the measured value stays live in it.
