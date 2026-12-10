# Paso cero (1.0-α0) — shell: ventana, sistema, input y pruebas (Z1, Z4, Z5, Z7, Z9)

**Fecha**: 2026-11-07 · **Versiones**: `gpui = { package = "gpui-pre", version = "=0.3.11" }` +
`gpui-kit = "=0.9.0"` (las últimas publicadas ese día; gpui-kit 0.9.0 depende de `gpui-pre =0.3.11`,
misma tanda), `tray-icon 0.25.1` + `muda 0.20.0` (las de Tauri hoy), `global-hotkey 0.8.0`,
`windows 0.61`. Windows 11 Pro 26300, dos monitores: 1920×1080 (primario) y 1080×1920
(secundario, a la izquierda), **los dos al 100 % (96 dpi)**.

Crate descartable, fuera de cualquier workspace, `CARGO_TARGET_DIR=D:\bakin-proto-target`.
Los JSON crudos de cada corrida están en `results/`.

## Cómo se corrió (sin tocar al usuario)

* Ventanas con `focus: false` y `show: false`; se muestran con `SetWindowPos(SWP_SHOWWINDOW |
  SWP_NOACTIVATE)`. Nada llama `activate_window`, `SetForegroundWindow`, `SetActiveWindow` ni
  `SendInput`; el mouse y el teclado reales no se tocan. Las pruebas de hit-test son **mensajes a
  nuestras propias ventanas** (`SendMessage(WM_NCHITTEST)`, `PostMessage(WM_MOUSEMOVE)` con
  coordenadas de cliente: el cursor no se mueve).
* Las ventanas se abren en el **monitor secundario** (los juegos suelen ir en el primario) y se
  cierran solas en ~2 s. Las capturas son solo de nuestras ventanas, con contenido generado.
* Nada en el registro: ni `bakin://`, ni el AUMID del toast (ver Z7).
* `--auto` (todas las comprobaciones, escribe `results-<label>.json`), `--empty` (ventana vacía:
  primer cuadro y memoria), `--interactive` (para las pruebas a mano), `--wfp X Y` (ayudante:
  `WindowFromPoint` desde **otro proceso**).

## Resumen por fila

| # | Qué | Resultado | Números |
|---|---|---|---|
| Z1 | compila y abre sin bordes, barra propia, 8 bordes, snap por hit-test, `show: false` sin destello | ✅ (flyout de snap: a mano) | 8/8 bordes, 5/5 áreas de la barra; primer cuadro 85–97 ms (vacía, release) |
| Z4 | topmost en caliente, click-through, dos ventanas, `focus: false`, DPI | ✅ con el plan B del click-through | topmost on/off/on en 0,9–1,6 ms; foco nunca nuestro (12 corridas) |
| Z5 | `Input` de gpui-kit: acentos, ñ, emoji, selección, pegado, Tab, IME | ✅ lo programable; queda lo de teclado real | 4 tests en verde; 1 hallazgo menor (emoji con tono) |
| Z7 | bandeja + menú, atajo global, SMTC, instancia única, deep link, toast | ✅ 4 de 6 probados de punta a punta; deep link y toast solo hasta donde no tocan el registro | pipe ida y vuelta 62–116 ms |
| Z9 | test `VisualTestContext`, sonda HTTP, `PrintWindow`, `first_frame_ms`, memoria | ✅ | PrintWindow 96 % con imagen (con y sin DComp); vacía 15,8 MB privados |

## Z1 — ventana

* **Compila y abre**: sí, con `gpui-pre =0.3.11` + `gpui-kit =0.9.0`. (No se pudo poner
  `default-features = false` en gpui: gpui-kit arrastra `gpui_platform` con sus features; en Windows
  no cambia nada porque son de Linux/macOS.)
* **Sin bordes + barra propia**: `TitlebarOptions { appears_transparent: true }`. Estilo
  `0x14cf0000` (conserva `WS_THICKFRAME`/`WS_MAXIMIZEBOX`: sombra, snap y animaciones de DWM siguen),
  ex-estilo `0x240100` (`WS_EX_NOREDIRECTIONBITMAP` = DirectComposition).
* **8 bordes de resize** (`WM_NCHITTEST` a 2–3 px del borde de la ventana): `HTLEFT`, `HTRIGHT`,
  `HTTOP`, `HTBOTTOM` y las 4 esquinas → **8/8**, con y sin DComp. Izquierda/derecha/abajo los da
  `DefWindowProc` (marco invisible de ~8 px por fuera del área visible); arriba lo calcula GPUI.
* **Áreas de la barra** (`window_control_area`): Drag → `HTCAPTION`, Min → `HTMINBUTTON`,
  **Max → `HTMAXBUTTON`** (es lo que hace aparecer el flyout de snap de Win11), Close → `HTCLOSE`,
  contenido → `HTCLIENT`: **5/5**. Ojo: GPUI decide por la **última posición del mouse que vio**
  (`window.mouse_hit_test`), no por el `lParam` del mensaje; por eso la prueba manda antes un
  `WM_MOUSEMOVE` a nuestra ventana.
* **`show: false` y mostrar tras el primer cuadro**: GPUI **dibuja y presenta el primer cuadro
  dentro de `open_window`, sincrónico**, aunque la ventana esté oculta (los cuadros por vsync no
  llegan a ventanas ocultas: `platform.rs:491`). Captura justo después de mostrar: **96 % del área
  con contenido** → sin destello (la captura oculta da 0 %, como corresponde). Tiempos desde que
  arranca el proceso: ventana vacía (release) dibujada a **84–97 ms**, visible ~3 ms después
  (dos corridas frías: 255 y 473 ms); la «principal» con 3 inputs de gpui-kit: 256–280 ms
  (carga del sistema de texto y del tema de gpui-kit).
* **Hueco de GPUI**: no hay «mostrar sin activar». La única forma propia de mostrar una ventana
  creada con `show: false` es `activate_window()`, que hace `SendInput(Alt)` +
  `SetForegroundWindow` (`gpui-pre-windows window.rs:817-866`). En la 1.0: un `show_no_activate`
  propio sobre el HWND, que además tiene que **sumar el offset del marco invisible** (este
  prototipo pasa el rectángulo de ventana tal cual y el cliente queda 16×8 px más chico), o abrir con
  `show: true, focus: false` (GPUI usa `SW_SHOWNOACTIVATE`) y aceptar mostrar antes del primer cuadro.

## Z4 — ventana: topmost, click-through, dos ventanas, foco, DPI

* **Topmost en caliente** (`SetWindowPos(HWND_TOPMOST/NOTOPMOST, SWP_NOACTIVATE)`): on → off → on,
  verificado con `WS_EX_TOPMOST`, en **0,9–1,6 ms** las tres; el primer plano no cambia.
* **Click-through** (mini 360×64 encima de la principal; mitad izquierda = región que deja pasar).
  «Otro proceso» = `WindowFromPoint` desde un proceso aparte, que es como el sistema enruta el
  mouse real:

  | Variante | ¿Dibuja? | Mismo hilo (otra ventana nuestra) | **Otra app** |
  |---|---|---|---|
  | (a) `SetWindowSubclass` + `HTTRANSPARENT` por región | sí | **pasa** (cae en la principal) | **no pasa** (sigue la mini) |
  | (b) solo `WS_EX_TRANSPARENT` | sí | — | **no pasa** |
  | (c) `WS_EX_LAYERED \| WS_EX_TRANSPARENT` (+ alfa 255) sobre `WS_EX_NOREDIRECTIONBITMAP` | **sí** (PrintWindow con imagen, igual que antes) | — | **pasa**, toda la ventana |

  Igual con y sin DComp. **Conclusión**: `HTTRANSPARENT` solo vale dentro del hilo (documentado por
  Windows; ahora medido). Para «el mouse atraviesa la mini y llega al juego/escritorio» hace falta
  (c), que es de **ventana entera**: el modo «atravesable» de la mini se prende y apaga entero (con
  un atajo global o desde la bandeja), no por regiones. (c) convive con DComp sin perder el dibujo.
* **Dos ventanas a la vez**: sí (principal + mini, dos swapchains, un proceso).
* **`focus: false` no roba el primer plano**: `GetForegroundWindow` antes / con las ventanas ocultas /
  al mostrarlas / al final: **nunca fue una ventana nuestra en 12 corridas**; en 10 quedó igual que
  antes; en 2 cambió a otra ventana que no era nuestra (actividad del usuario durante la corrida).
* **DPI por monitor**: los dos monitores están al **100 % (96 dpi)**; GPUI `scale_factor` 1,0 y sus
  `displays()` coinciden con `EnumDisplayMonitors` (`DISPLAY1` 0,0 1920×1080 primario; `DISPLAY2`
  −1080,−383 1080×1920). **No se pudo probar 100 % + 150 %** sin cambiar la escala del usuario: queda a
  mano.

## Z5 — input (`Input` de gpui-kit)

Tests en `tests/z5_z9.rs` (`cargo test`, sin GPU, sin tocar el teclado real):

* `z5_accents_enye_emoji_selection_paste`: escribe `canción ñandú ¿qué? 🎵👍🏽` (con
  `simulate_input` de gpui) → exacto; `ctrl-a ctrl-v` pega `Ünïcödé · 日本語 ✓` → exacto;
  `ctrl-a ctrl-c` lo devuelve al portapapeles. ✅
* `z5_tab_order_three_inputs_and_button`: Tab input 1 → 2 → 3 → botón, Shift+Tab vuelve al 3, y el 3
  tiene el foco de teclado de verdad. ✅ (gpui-kit los ordena solo; no hizo falta `tab_index`.)
* `z5_dead_key_and_ime_composition_protocol`: por el protocolo de entrada de la plataforma (lo que
  GPUI recibe de `WM_IME_COMPOSITION`/teclas muertas): `´` marcado → `é` confirmado; `にほん`
  marcado → `日本`; `zhong` → `中`. Resultado `é日本中`. ✅
* **Hallazgo (menor)**: Shift+← sobre `👍🏽` selecciona **un code point** (el modificador de tono),
  no el grafema entero: queda `👍`. Lo mismo que hará Backspace. Para la 1.0 es cosmético; se anota
  para avisar upstream si molesta.

**A mano (no se puede sin el teclado real)**: ver «Lo que tiene que probar el usuario».

## Z7 — sistema, dentro del loop de GPUI

* **Bandeja** (`tray-icon` + `muda`): el ícono (generado) y el menú («Mostrar prototipo», «Salir del
  prototipo») se crean en el hilo de GPUI; sus mensajes los bombea el `GetMessage` de GPUI y los
  eventos (`MenuEvent::receiver`, `TrayIconEvent::receiver`) se leen cada 100 ms desde el
  foreground executor. Creación ✅; el clic en el menú es a mano.
* **Atajo global** (`global-hotkey`): `Ctrl+Alt+Shift+F12` registrado y desregistrado OK (nunca se
  apretó). ✅
* **SMTC**: ventana `STATIC` oculta propia **en el hilo de GPUI** +
  `ISystemMediaTransportControlsInterop::GetForWindow` → OK. **Ojo**: los controles nacen con
  `IsEnabled = true`; el prototipo los apaga al instante (la Bakin del usuario es la dueña de las
  teclas multimedia). En la 1.0 hay que fijarlo explícito. ✅
* **Instancia única** (mutex con nombre `Local\…` + named pipe con `PIPE_REJECT_REMOTE_CLIENTS`): una
  segunda copia con `bakin-proto://open?x=1&y=%C3%B1` le pasa sus argumentos a la primera y sale con
  código 0; ida y vuelta **62–116 ms**. ✅ Para la 1.0: DACL explícita del pipe (solo el usuario).
* **`bakin://`**: **no se registró** (regla). La función que escribe
  `HKCU\Software\Classes\<esquema>\shell\open\command` compila y nunca se llama. GPUI sigue con
  `register_url_scheme` = «unimplemented» en Windows (`platform.rs:1152`) y `on_open_urls` no se
  dispara: el link llega por `argv` a la segunda instancia → pipe (probado arriba).
* **Toast con AUMID**: `set_app_identity` es seguro (solo `SetCurrentProcessExplicitAppUserModelID`).
  **`show_system_notification` de gpui-pre escribe el registro** en el primer toast
  (`HKCU\Software\Classes\AppUserModelId\<id>\DisplayName`, `system_notifications.rs:191`), así que
  **no se llamó**. Lo que sí: `CreateToastNotifierWithId` OK y el XML del toast se arma; `Setting()`
  da `0x80070490` (AUMID sin registrar, esperable). Para la 1.0: o se acepta esa clave (la crea el
  instalador y se borra al desinstalar) o se usa el AUMID del acceso directo del instalador con
  nuestro propio notifier. Mostrar un toast de verdad queda a mano.

## Z9 — pruebas

* **Capa 1**: `z9_click_and_keys_with_visual_test_context` — `VisualTestContext::from_window`,
  `simulate_click` en el centro del botón (bounds sacados del árbol de gpui-kit) → `clicks == 1`;
  clic en el input + `simulate_input("hola")` + `simulate_keystrokes("backspace backspace")` +
  `simulate_input("y")` → `hoy`. ✅ `cargo test`: 4/4 en 0,02 s. (Se probó que las aserciones
  muerden cambiando una a propósito.) gpui-kit 0.9 trae además `test::TestWindowExt`
  (`find(id).bounds()/focused()/value()`, `click`, `press`, `input`) y `TestInput` para IME: sirve
  directo para la capa 1 de la 1.0.
* **Sonda** (`feature = "probe"`, en `default` solo en este prototipo): HTTP en `127.0.0.1:<puerto
  al azar>`, token de 32 bytes de `getrandom` escrito en `<out>/probe.json`; sin token o con token
  malo → **401**; `Host` que no sea loopback → 403 (implementado, no ejercitado). `/tree` → 11 nodos con `id`, rol y bounds
  (registro propio con un `canvas` de medida en cada elemento; no hizo falta tocar gpui),
  `/screenshot`, `/metrics` (primer cuadro, memoria). Probada desde el propio proceso y desde
  PowerShell contra el modo `--interactive`.
* **`PrintWindow` sobre DirectComposition**: con `PW_RENDERFULLCONTENT` **da imagen** (96 % del
  área con contenido; el PNG muestra la ventana tal cual) con DComp y con
  `GPUI_DISABLE_DIRECT_COMPOSITION=1`. Con flags 0: negro (0 %) con DComp y casi negro (4 %) sin
  DComp. La captura incluye el marco invisible de 8 px (izquierda/derecha/abajo): para comparar
  imágenes hay que recortar al rectángulo de cliente.
* **`first_frame_ms`**: ver Z1 (84–97 ms vacía en release; 256–280 ms la principal).
* **Memoria (working set privado)**, release: ventana vacía **15,8 MB** (5 de 6 corridas; una fría
  dio 47 MB); principal + mini + bandeja + sonda (debug): 23–29 MB.
* **Narrador / AccessKit**: no probado (necesita al usuario). gpui-pre 0.3.11 trae
  `accesskit_windows 0.34`.

## Compuerta Z-GO (las filas de este prototipo)

| Condición | Veredicto |
|---|---|
| Z1 abre sin destello y con snap | ✅ sin destello (captura) y `HTMAXBUTTON` en el botón de maximizar; que el flyout aparezca al pasar el mouse lo confirma el usuario |
| Z4: click-through por subclass funciona con DComp | ❌ para otras apps (solo dentro del hilo) → **plan B** de la propia compuerta: `WS_EX_TRANSPARENT` solo tampoco alcanza; **`WS_EX_LAYERED \| WS_EX_TRANSPARENT` sí**, con DComp y dibujando. No hace falta la ventana `PopUp` opaca aparte |
| Z7: los cinco mecanismos andan en el loop de GPUI | ✅ bandeja, atajo global, SMTC (sin ventana aparte: en el hilo de GPUI) e instancia única; `bakin://` y toast hasta el borde del registro (a mano el toast) |
| Z9: `PrintWindow` da imagen | ✅ con DComp (no hace falta el plan B `GPUI_DISABLE_DIRECT_COMPOSITION`) |

## Lo que tiene que probar el usuario (a mano, cuando no esté jugando)

Desde `desktop/proto/shell`:
`$env:CARGO_TARGET_DIR='D:\bakin-proto-target'; cargo run -- --interactive --out $env:TEMP\bakin-proto`
(abre la principal y la mini en el monitor secundario, la mini arriba de todo con su mitad izquierda
atravesable por subclass, y el ícono de la bandeja; se cierra con «Salir del prototipo» en la bandeja
o cerrando las ventanas).

1. **Snap**: pasar el mouse sobre □ → aparece el flyout de diseños de Win11; Win+Z; arrastrar al borde.
2. **Bordes**: agrandar desde los 4 lados y las 4 esquinas; arrastrar desde la barra; doble clic en la
   barra maximiza/restaura; –, □ y ✕ andan.
3. **Sin destello**: al abrir no se ve un cuadro transparente/blanco antes del contenido.
4. **Teclado español**: teclas muertas (´ + e → é, ¨ + u → ü, ´ + espacio → ´), la tecla ñ, `¿¡`,
   AltGr; Win+. (panel de emoji) y elegir 👍🏽; pegar texto desde el navegador; Shift+flechas,
   Ctrl+A/C/X/V/Z; Tab y Shift+Tab entre los tres campos y el botón.
5. **IME** (si se agrega japonés o chino en Configuración): componer にほん → 日本 y ver que la ventana de
   candidatos sale **pegada al cursor**.
6. **Mini**: queda arriba de todo; clic en su mitad izquierda → llega a la principal si está debajo,
   pero **no** a otra app (es lo esperado: ver Z4).
7. **Bandeja**: clic derecho en el ícono violeta → el menú nativo; «Salir del prototipo» cierra.
8. **DPI mixto**: si se quiere, poner un monitor al 150 %, abrir el prototipo y arrastrar la ventana de
   un monitor al otro: el texto tiene que quedar nítido y del mismo tamaño aparente.
9. **Narrador** (Ctrl+Win+Enter): ¿lee los campos y el botón? ¿algún cierre inesperado?
10. **Toast**: no está en el modo interactivo a propósito (escribiría el registro); se prueba en α1 con
    la decisión de Z7.

## Para la 1.0 (lo aprendido)

* `show_no_activate()` propio (con el offset del marco) y **nunca** `activate_window()` salvo tras un
  gesto del usuario (`bring_to_front()` único, TEST §2.3).
* Click-through de la mini = `WS_EX_LAYERED | WS_EX_TRANSPARENT` de ventana entera, con un atajo/bandeja
  para volver; la subclass solo sirve para regiones que dejen pasar a otra ventana de Bakin.
* SMTC: fijar `IsEnabled` explícito; puede vivir en el hilo de GPUI (no hace falta hilo propio).
* Pipe de instancia única con DACL del usuario; el link `bakin://` llega por `argv` → pipe.
* Toast: decidir entre la clave `AppUserModelId` que escribe gpui-pre o el AUMID del instalador.
* La capa 1 de pruebas se apoya en `gpui_kit::test` (find/click/press/input/TestInput); la sonda se
  arma con un registro propio por `canvas`, sin parchear gpui.
