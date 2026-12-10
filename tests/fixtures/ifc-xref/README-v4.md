# V4 integration fixtures

- `saved-v3-xref.dxf` is a synthetic two-wall drawing actually saved by the
  previous /3 OCS implementation. It contains the comparison packet and dimension
  associations; it is not reconstructed by a replacement V3 generator.
- `saved-v3-source.ifc` is the exact source of that accepted snapshot. Copy it
  beside the drawing as `building.ifc` when testing. Its SHA-256 is
  `146553adbae57f732d3997bee81a963d409020693fc71c74e1544116cfac6152`.
- `horizontal-cylinder.ifc` has a horizontal radius-1 m, length-4 m cylinder,
  centre height 1.5 m. Use cut height 2.6 m and depth 3 m to see the complete
  projection below the cut. Two long silhouettes at y = +/-1 m are required;
  the old /3 candidate selection omitted them.
- `ambiguous-edge.ifc` declares three nondegenerate triangles sharing an edge.
  Reloading it must not replace an accepted XREF with topology-partial output.

The DXF is generated test material, with no user drawing or IFC included.
