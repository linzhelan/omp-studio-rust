# File tree context menu — Linux GUI smoke

This test used a byte-identical copy of the integrated Linux debug executable built 2027-01-02 at 08:19, SHA-256 `70c47a711189ed7f5cee4806a53ee4f4e8c4cfbeb2f2b4cc50ece29447b43659`. This is not a test of the final distributed Windows package.

## Isolation

Start the copied executable in Xvfb (1440×1000, software rendering) with fresh HOME, XDG and OMP_STUDIO_HOME. Seed exactly one disposable project with `sub/proof.txt` containing `SYNTHETIC_FILE_MENU_FIXTURE\n` and one empty session in that project. Set runtime to an intentionally nonexistent path, disable periodic update checks, direct HTTP/HTTPS/ALL_PROXY at 127.0.0.1:9, and use no credentials. Drive native GUI with xdotool, read actual X11 CLIPBOARD selection using Tk's clipboard_get on the same display. No model, tools, system file manager or external editor were launched.

## Observed results

- **Sidebar and main Files**: expand the folder via ordinary left-click, right-click `proof.txt`; each has a genuine contextual menu. Linux external editor item is disabled and explicitly marked unverified.
- **Clipboard x4**: select both relative and absolute path actions independently in each view; X11 returned byte-exact `sub/proof.txt` (twice) and the fixture's canonical absolute filename (twice).
- **Current session draft**: from sidebar choose “添加 @ 引用到当前对话草稿”; true composer shows `@"./sub/proof.txt"`. Choose attachment; the composer shows one UTF-8 attachment with the synthetic text preview and the status confirms no content was sent. Runtime still not ready; the persisted sole session's messages array is empty.
- **Dirty guard in both views**: open via main Files ordinary click; enter `DIRTY_UNSAVED_FIXTURE` on line 2 without saving. Both context menus disable reference, attachment and external edit, show the unsaved-draft explanation, while copy remains available. Absolute copy in main Files succeeded while dirty. Sidebar disk preview explicitly warns about independent unsaved draft; disk file remains byte-exact original.
- **No launch test**: system file manager menu item was visible, but intentionally not invoked; no desktop file-manager integration or external editor confirmed. Native Windows/macOS external text edit dispatch has still not been GUI-tested. This test does not establish behavior of Windows shell associations.

Screenshots (unmodified Xvfb output, synthetic data only):

- [Sidebar native context menu](file-menu-smoke/03-sidebar-menu.png)
- [Reference and attachment in unsent draft](file-menu-smoke/07-sidebar-attachment.png)
- [Main Files native context menu](file-menu-smoke/09-main-files-menu.png)
- [Main Files dirty-document guard](file-menu-smoke/13-main-dirty-guard.png)
- [Sidebar dirty-document guard](file-menu-smoke/16-sidebar-dirty-guard.png)
