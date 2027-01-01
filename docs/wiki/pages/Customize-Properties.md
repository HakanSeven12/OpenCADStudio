# Customize: Properties of Objects

Part of the Customize window, opened with [`CUI`](CUI-Command). On the **Properties** page you choose, for each kind of object, what the small panel and the tooltip on an object show.

![The Properties page with a circle picked](images/screens/customize-properties.png)

## Example: the linetype of a circle in its tooltip
1. Open [`CUI`](CUI-Command) and choose **Properties**.
2. Pick **Circle** on the left.
3. Tick **Linetype** in the column **Tooltip**. The preview beside the table shows it at once.
4. Choose **Apply** and hold the pointer on a circle in the drawing.

## Quick Properties and the tooltip
Which properties Quick Properties ([`QPMODE`](QPMODE-System-Variable)) and the tooltip on an object ([`ROLLOVERTIPS`](ROLLOVERTIPS-System-Variable)) show.

1. Pick a kind of object on the left, such as **Circle**, or a group such as **Dimension** to change every kind in it at once. The arrow of a group shows its kinds.
2. Tick the properties to show in the table: under **Quick** for Quick Properties, under **Tooltip** for the tooltip. Beside the table both show as they will look.
3. Choose **Apply** and select an object, or hold the pointer on it, to see the result.

- **All objects** changes every kind of object at once, also those you set before; the parts of objects keep theirs. A dash in a box means that only some kinds show the property, or only the closed objects of one.
- A kind you changed is marked *(edited)*. **Revert to default**, above the table or in the **⋯** menu of the row, puts back what OCS has.
- **Kinds of objects**, **Parts of objects** and the categories of properties fold shut with their arrow.
- At a group the table has the properties that every kind in it has.
- The copy button above the table has **Copy Quick to Tooltip** and **Copy Tooltip to Quick**, which give one place the list of the other.
- The eye above the table leaves a kind of object out of Quick Properties: the panel does not open for it while `QPMODE` is 2. While it is 1 the panel shows the properties of **Other objects** for it. **Show in Quick Properties** in the **⋯** menu of the row does the same. A tick under **Quick** lists the kind again.
- **Parts of objects** has the lists for the faces, edges and vertices of solids, surfaces, meshes, regions and polylines, which the tooltip shows while you hold <kbd>Ctrl</kbd>.
- Some properties, such as the area of a polyline, show only when the object is closed. Polylines, ellipses and splines have **Open** and **Closed** under them for that; a dash at the kind itself means that only the closed ones show it. What the open ones show, the closed ones show too.

  For example, tick **Length** under **Open** and **Area** under **Closed** of a polyline: an open polyline shows its length, a closed one its length and its area.
