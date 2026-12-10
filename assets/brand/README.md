# Bakin's icon

The art is the user's own, drawn in Inkscape. Never redraw or restyle it.

* `Oscuro.svg`: the dark-filled «Bak» with its gradient outline and contour lines. The icon uses this one.
* `Claro.svg`: the light version.
* `Proyecto.svg`: the Inkscape project.

These files are kept byte for byte (`.gitattributes`).

`icons/` is generated from `Oscuro.svg` and committed, so a build never needs Inkscape:

* **48 px and up:** the whole «Bak», centred on a light rounded plate (gradient #FAF6FF → #E2D6FA, radius 22 %, 12 % margin).
* **16, 20, 24, 32 and 40 px:** only the «B», cut from the same art, at 78 % of the height.
* `<N>x<N>.png` for N = 16, 20, 24, 32, 40, 48, 64, 128 and 256.
* `mark/<N>.png` for N = 24, 30, 36, 42, 48, 60 and 72: the top bar's 24 px mark, always the «B», at 100 % to 300 % scaling (the bar draws the one for the window's scale, 1:1; `mark/24.png` is `24x24.png`). `-marks` writes only these.
* `bakin.ico` holds all nine sizes.
* The browser extension's `extension/icons/icon{16,32,48,128}.png` are generated too.

Where they're used:

* `bakin.ico`:
  * built into bakin.exe as resource 1 (`desktop/app/build.rs`), which covers the windows, the mini, the taskbar, the shortcuts and the tray;
  * the installer and uninstaller (`packaging/installer/bakin.nsi`);
  * the frozen engines (`packaging/build-*.ps1`).
* `128x128.png`: `bakin.png` in the install folder and the notifications' AUMID icon.
* `256x256.png`: the phone page.
* `mark/`: the main window's top bar, next to «Bakin» (`desktop/gui/src/images.rs`, `brand_mark`).

## Regenerate

You need Windows and Inkscape 1.4. The art's text is Times New Roman.

```
go -C tools/geniconset run . -preview %TEMP%\bakin-icon-preview\icons.png
```

Then look at the preview before committing. It shows every size on dark (#202020) and on light (#F3F3F3), at 1:1 and enlarged ×4 up to 64 px.
