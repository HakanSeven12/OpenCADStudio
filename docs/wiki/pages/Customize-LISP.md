# Customize: LISP

Part of the Customize window, opened with [`CUI`](CUI-Command). On the **LISP** page you name the LISP files that go with your toolbars and menus. To try a file, or to load one only for yourself, use [`APPLOAD`](APPLOAD-Command).

![The LISP page with a file picked](images/screens/customize-lisp.png)

## Example: from a LISP file to a button
1. Save this as `square10.lsp`. It makes the command `SQUARE10`, which draws a square of 10 by 10 at a point you pick:

   ```lisp
   (defun c:SQUARE10 (/ p)
     (setq p (getpoint "\nCorner of the square: "))
     (if p (command "_.RECTANG" p (mapcar '+ p '(10 10 0))))
     (princ))
   ```

2. Open [`CUI`](CUI-Command), choose **LISP**, right-click the file's name at the top of the tree and choose **Add LISP file…**. Pick `square10.lsp`; `SQUARE10` is listed under it.
3. Go to the **Ribbon** page and unfold one of your own panels under **Panels** ([how to make one](Customize-Ribbon)).
4. Search `SQUARE10` in the **Command List** and drag it into the panel's row. That makes a tool for it.
5. Pick the new button. Use the **…** button beside its image to give it a picture: a built-in icon, a picture file, or up to three letters. Without one the button has no picture of its own.
6. Choose **Apply**. The button runs `SQUARE10`, in every drawing.

## LISP files
*In the desktop app only.* A customization file can name LISP files. They load in every drawing, when it opens and after **Apply** in the drawings that are open. The plugin **OpenCAD LISP & IDE** runs them; without it the files stay in the list but do not load, the page says so, and OCS asks about them once the plugin is there.

- The page lists the LISP files per customization file, with the commands each one defines. Right-click a file's name, or use its **⋯** button, for **Add LISP file…**; a LISP file has **Load** (on or off), **Show in folder** and **Remove**.
- The files load from the top down, so of two that define the same command the lowest counts. **Move up** and **Move down**, on a file's right-click menu or with the arrows above the list, change the order within a customization file; drawings that are open keep what they loaded. A `.mnl` always comes first.
- A `.mnl` file with the name of a partial file, in the same folder, loads along with it.
- The commands are in the group **LISP** of the Command List on the other pages. Drag one to a toolbar, a menu or the ribbon: that makes a tool for it.
- Pick a command to see under **Used in** which toolbars, menus, ribbon panels and keys run it. Double-click a place to go to it.
- A LISP command with the name of a command of OCS replaces it. The page says which.
- LISP files you add yourself load without a question. For those of a partial file you load, OCS asks first, and again when such a file has changed: LISP can run any command in your drawings and load other files. What you do not allow stays in the list, with **Allow…** in its properties.
- A file loads once in a drawing. When you change a LISP file, the drawing has the new version after you close and open it again. After **Remove**, its commands work until the drawing closes. When a removed file comes back with a customization file, you are asked about it again.
- A file that is also in the startup list of `APPLOAD` loads once. That list stays as it is.
- `S::STARTUP` runs once in each drawing, after these files and those of `APPLOAD`, so a file of this page can define it or add to it.
- A file is looked for at its path, then beside the customization file, then in the `Support` and `scripts` folders of your settings.
- **Save partial file as…** to another folder offers to copy its LISP files there. A file there with the same name and other contents is not overwritten. A file that stays behind is listed by its full path.

The files in the picture, `ART.lsp`, `GRSC.lsp` and `WeldSymOCS.lsp`, are from [OCS_tools by BeeBeeSix](https://github.com/BeeBeeSix/OCS_tools/tree/main/OCS-Lisp) (licence GPL-3.0).
