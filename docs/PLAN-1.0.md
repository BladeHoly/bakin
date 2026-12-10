# Bakin 1.0 — el plan detallado

> Escrito el 2026-11-07 sobre `dev` (557a072). Es la ficha larga de la sección «1.0» de
> `docs/PLAN.md` §4, que ahora es un resumen y apunta acá. Se lee y se trabaja como dice
> `docs/PLAN.md` §2 (una ficha por ítem; el orden es el de este archivo; cada ítem se marca ✅ acá
> y en `docs/HANDOFF.md`). Todo lo que afirma sale de las investigaciones del 2026-11-07 en
> `docs/research/` y se cita por archivo y sección; **ningún número de acá se midió de nuevo**:
> los *(suposición)* de las investigaciones siguen siendo suposiciones hasta el paso cero.
>
> Investigaciones base: `2026-11-07-gpui-en-windows.md` (GPUI), `2026-11-07-optimizaciones-1.0.md`
> (OPT), `2026-11-07-paridad-1.0.md` (PAR), `2026-11-07-pruebas-sin-cdp.md` (TEST),
> `2026-11-07-rust-y-python.md` (RYP), `2026-11-07-seguridad-1.0.md` (SEC),
> `2026-11-07-refraccion-del-escritorio.md` (REF), `2026-11-07-novedades-1.0.md` (NOV). Abajo se
> citan con esas siglas: «OPT A1» = tabla A, fila 1 de optimizaciones; «PAR §7.2» = sección 7.2
> de paridad.

---

## 0. Cómo leer este plan

* **Ficha de ítem** = la de `docs/PLAN.md` §2: Qué / Cómo (archivos, crates) / Riesgos / Listo
  cuando / Chequeos / Tamaño. Costos en la escala de PLAN §2: **S** medio día, **M** 1–2 días,
  **L** 3–5 días, **XL** más de una semana (se parte). Las investigaciones usan otra escala (OPT:
  S horas, M días, L semanas; RYP: S ≤ 1 día, M 2–4 días, L 1–2 semanas): acá están convertidas.
* **Estado**: ⬜ pendiente · 🟡 en curso · ✅ hecho (con commit) · ⏸ postergado (con motivo).
* **Fases** en orden: «0.25 previa» (arreglos chicos, hechos en otra sesión salvo uno) → **1.0-α0 Paso
  cero** (prototipo y mediciones, con compuertas) → α1 Cimientos → α2 Mini → α3 Índice → α4
  Música → α5 Cola y modo juego → α6 Descargas y Convertir → α7 Imágenes, Configuración y
  Apariencia → **1.0-β Cierre** → **1.0.0**. Son hitos de trabajo, no publicaciones: **no hay
  ninguna publicación entre la 0.13.2 y la 1.0.0** (decisión del usuario).
* **Compuertas (go/no-go)**: cada fase termina con una tabla de condiciones medibles. Si una
  falla, la fase no cierra; lo que no llega se achica o se posterga, nunca se publica a medias.
* **Reglas nuevas de la 1.0** (además de las de `CLAUDE.md` y PLAN §1):
  1. Las pruebas **nunca tocan el mouse, el teclado ni el foco del usuario** (TEST §2.3): nada de
     `SendInput`, `SetForegroundWindow`, `click_input()`; ningún smoke ni ventana mientras el
     usuario juega.
  2. **Un escritor por archivo y por versión** (RYP §7): el lado que no es dueño lee y no escribe.
  3. **Medir siempre en release** (OPT A13): la copia de prueba se compila `--release --features
     probe`; nada de números de debug en `budgets.json` para la interfaz nativa.
  4. **Lo que hoy existe en la interfaz se conserva tal cual** salvo decisión escrita (PAR §0 y
     la lista de §6 de este archivo): textos entre comillas, atajos, clic derecho, estados
     recordados, deshacer, preguntas de una sola vez.

---

## 1. Lo decidido por el usuario (2026-11-07)

Estas decisiones mandan sobre cualquier ítem de abajo:

1. **1.0 = interfaz nativa con GPUI, sin WebView**, pantalla por pantalla. **La app actual
   (Tauri) sigue siendo la instalada hasta que la nueva la iguale; no se envía ningún híbrido.**
   Metas medibles: ventana abierta ≤ 100 MB, visible en < 1 s.
2. **No se publican la 0.14–0.24.** La próxima publicación es la 1.0, con un solo registro de
   Novedades por funciones (borrador: NOV). La prueba a mano del usuario, después de la 1.0.
   Publicaciones y pushes al repo público **solo con el OK explícito del usuario**, cada vez.
3. **Apariencia**: transparencia y vidrio a gusto, basados en glass-midas (preajustes +
   «Personalizado»); refracción sobre lo que Bakin dibuja; **«Refractar el escritorio»** opcional,
   apagado por defecto, con DXGI Desktop Duplication y los trucos de costo (REF «Los trucos»).
   **Cuál preajuste es el predeterminado (Sobrio opaco o Vidrio desenfocado) lo decide el usuario
   después de las mediciones del paso cero** (§11, decisión D1). **Tomada el 2026-12-07: Cristal para las instalaciones nuevas; quien ya usaba Bakin conserva su aspecto (QA C811).**
4. **«Mandar a Bakin»** desde el celular encola directo (ya hecho, C101).
5. **Antes del prototipo, arreglos chicos** (fase «0.25 previa», otra sesión en paralelo): anillo
   de audio lock-free + prioridad MMCSS, `player.json` por ids y solo al cambiar, restos de voseo,
   seguridad barata (código LAN de 12, aviso en la PC cuando el celular manda un enlace, vista
   previa del respaldo con nombres + lista blanca de ajustes, nombres de cookies de Google en el
   redactor, SECURITY.md al día), `cryptography` fuera del motor.
6. **Recomendaciones de las investigaciones que este plan adopta** (si se desvía, lo dice en el
   ítem): `gpui-pre` fijado con `=` + `gpui-kit` (GPUI «Estabilidad de la API»); binario nuevo y
   crate núcleo compartido sin Tauri (GPUI «Convivir con Tauri», RYP §8 paso 0); índice en Rust
   antes de la pantalla Música (OPT decisión 4); el motor no arranca al iniciar (OPT K1); Python
   solo para el catálogo de YouTube Music al final (RYP §9: ~20 MB, MIT); vidrio con imágenes
   pre-desenfocadas + capa DirectComposition aparte para el escritorio, **sin fork de gpui en la
   1.0** (OPT decisión 1 camino b, GPUI «Shaders propios» caminos b y c); modo juego automático
   (OPT C1); caché LRU de imágenes y miniaturas al tamaño (OPT A1, A2); tres capas de prueba y
   guardia sobre `activate_window` (TEST §3, §2.3); cadena de suministro (SEC §12.3); SignPath
   con la 1.0 (SEC §12.7); accesibilidad vía AccessKit si aguanta (GPUI «Lectores de pantalla»).

---

## 2. Metas y presupuestos de la 1.0

Los de PLAN §5 siguen; se suman (OPT N2) y se miden en release con `BAKIN_MEASURE=1` (OPT N1).
Van a `packaging/budgets.json` y `docs/QA.md` › Budgets (un test los compara).

| Clave | Objetivo (release) | Cómo se mide | Desde |
|---|---|---|---|
| `first_frame_ms` | ≤ 500 (meta del usuario: visible < 1 s) | `measure.json`: proceso lanzado → primer `draw` (`on_next_frame`) | α2 (mini), α4 (ventana) |
| `window_open_mb` | **≤ 100, duro** (deja de ser `warn_only`) | suma de procesos, 10 s después de la biblioteca visible, 5200 temas + 300 fotos | α4 aviso, β falla |
| `idle_frames_per_min` | ≤ 5 | cuadros dibujados en 60 s sin eventos | α2 |
| `scroll_frame_p95_ms` | ≤ 8 | scroll de 5000 filas, p95 por cuadro | α4 |
| `gpu_idle_pct` | < 1 % | PDH «GPU Engine» del proceso, 10 s | α2 |
| `mini_mb` | ≤ 45 (medido en 0.17.3: 46 sin LRU) | C116 | α2 |
| `tray_music_mb` | ≤ 20 (OPT C7: soltar caché y atlas al cerrar) | C9/C10 nativos | α3 |
| `tray_downloads_mb` | ≤ 100 **sin contar yt-dlp en espera** (RYP §8 paso 4) | motor falso | α5 |
| `engine_mb` | ≤ 30 (meta RYP §9: 20–25) | `bakin-catalog` corriendo | β |
| `installer_mb` | ≤ 40 | `release.ps1` imprime | β |
| «Impacto en el juego» | sin presupuesto numérico: **protocolo manual** con PresentMon (OPT N3) | juego fijo del usuario: sin Bakin / bandeja sonando / mini arriba / ventana con cada preajuste | α0, α5, β |

> Desvío: OPT N2 propone `installer_mb ≤ 20` suponiendo motor sin Python; como el catálogo queda
> en Python (RYP §9, ~18–22 MB en disco), el número honesto es ≤ 40 (hoy ≈ 20 + motor de 46). Se
> ajusta en β con el instalador real.

---

## 3. La arquitectura a la que vamos

```
desktop/
  core/        bakin-core   (lib, sin Tauri ni GPUI): paths, migrate, meta, index, tags(lofty),
                            thumbs, trash, music (plays/vistas/playlists/mixes/stats/dupes/
                            tagclean/tagfix/mirror), queue, scheduler, mediadl, tools, vault,
                            credstore, wallhaven, lyrics, musicbrainz, backup, settings, i18n,
                            gamemode, measure, log(redact)       ← lo usan los dos binarios
  gui/         bakin-ui     (lib, GPUI = gpui-pre fijado + gpui-kit): tokens de glass-midas,
                            componentes con test_id, pantallas, sonda (feature probe).
                            Carpeta `gui/` y no `ui/`: `desktop/ui/` es la interfaz web que la
                            app de Tauri sigue usando hasta β
  app/         bakin        (bin nuevo): ventana principal + mini, tray-icon/muda, global-hotkey,
                            auto-launch, instancia única, bakin://, updater, SMTC, LAN, player
  src-tauri/   bakin-desktop (bin actual, Tauri): se mantiene como la app instalada; usa
                            bakin-core detrás de flags solo para verificar; se borra en β
engine/        bakin-catalog (Python: requests + ytmusicapi): catalog_*, spotify_*, read_text_file
```

* **Proceso**: la interfaz, el reproductor, el índice, la cola y el servidor de casa viven en el
  proceso del shell; **el motor no existe salvo mientras el usuario busca en el catálogo** (RYP
  §9). Entre procesos sigue el contrato de hoy: JSON Lines por stdin/stdout (`engine.rs` sin
  cambios) + archivos con **un dueño** (RYP §7, tabla de dueños).
* **GPUI**: `gpui = { package = "gpui-pre", version = "=0.3.x" }` + `gpui-kit` de la misma
  tanda; `default-features = false` (OPT A11); `[patch.crates-io]` listo para `gpui-pre-windows`
  pero **sin fork en la 1.0**. Lo que GPUI no trae se construye con `windows-rs` sobre el HWND
  (GPUI «Tabla por necesidad»): topmost, click-through, bandeja, deep link, instancia única,
  reducir movimiento, drop de enlaces.
* **Vidrio** (OPT decisión 1, B1–B6; GPUI «Shaders propios»): (b) fondo procedural estático y su
  versión desenfocada como texturas, cada superficie de vidrio = recorte + tinte + borde + brillo
  (el «frost» de glass-midas); lo que se mueve debajo va sólido/translúcido; (a) `Blurred`/Mica de
  DWM para la ventana; (c) capa DirectComposition propia **debajo** del target de GPUI para
  «Refractar el escritorio». Tokens y receta en el repo de glass-midas como crate
  `glass-midas-gpui` (ver D13).
* **Pruebas** (TEST §3): capa 1 `cargo test -p bakin-ui` (`TestAppContext`, sin GPU, CI siempre);
  capa 2 `ui-smoke.mjs` → sonda HTTP en loopback con token (`feature = "probe"`, nunca en
  release); capa 3 pocas capturas con tolerancia (`PrintWindow(PW_RENDERFULLCONTENT)`).

---

## 4. Las fases, de un vistazo

| Fase | Qué entrega | Compuerta principal | Decide el usuario |
|---|---|---|---|
| **0.25 previa** ✅ 8/8 | arreglos chicos antes del prototipo (C114, C115); `cryptography` fuera: motor de 46 a 36 MB | pytest/cargo/smoke en verde | — |
| **1.0-α0 Paso cero** | prototipo GPUI: vidrio en tres modos, ventana, input, lista, sistema, sin GPU, sonda, presupuestos; PresentMon con juego | las 8 pruebas de GPUI «Qué tiene que probar el prototipo» + protocolo del juego | **D1** preajuste por defecto; **D2** `gpui-pre` y capa (c); **D3** protocolo del juego |
| **1.0-α1 Cimientos** | workspace (`core`, `ui`, `app`), paths/migrate portados, tokens y componentes, LRU, sonda, `bring_to_front()`, medición, cadena de suministro | `cargo test` verde; ids y tags idénticos a Python; sonda ausente del release | D13 crate de glass-midas |
| **1.0-α2 Mini** | el modo mínimo en GPUI (bar/card/info), bandeja, reproductor en proceso | C116; ≤ 45 MB, < 250 ms, 0 % CPU; el usuario lo aprueba a la vista | **D4** |
| **1.0-α3 Índice** | biblioteca en Rust (0.19.1), arranque sin motor, bandeja liviana | smoke completo con `BAKIN_LIB=rust`; abrir desde la bandeja < 300 ms; sin motor | D5 SQLite (técnica, se informa) |
| **1.0-α4 Música** | núcleo de Música en Rust + la pantalla Música, reproductor, cola, letra, playlists, arreglar | tests portados; ≤ 100 MB y < 1 s con 5200 temas; **el usuario la usa una semana** | **D6** |
| **1.0-α5 Cola y modo juego** | cola y programador en Rust (0.19.2), motor stateless, modo juego automático | `test_background` portado; C12 → A; `queue.json` ida y vuelta; PresentMon con descarga | D7 límite de velocidad en juego |
| **1.0-α6 Descargas y Convertir** | yt-dlp/ffmpeg/herramientas/vault en Rust; pantallas Descargas, Convertir, hub, presets | tests portados; descarga real de prueba termina y se cancela matando el árbol | — |
| **1.0-α7 Imágenes, Configuración, Apariencia** | Wallhaven/LRCLIB/MusicBrainz/respaldo en Rust; Imágenes, visor, fondos, Configuración entera, Apariencia, «Refractar el escritorio» | tests portados; respaldo ida y vuelta; paridad §6 completa | **D8** video en el visor; **D9** refracción del escritorio va o cae a 1.0.x |
| **1.0-β Cierre** | chrome e integración sin Tauri, borrar WebView, motor `bakin-catalog`, seguridad con la 1.0, accesibilidad, H.3–H.6, Novedades, docs | todos los presupuestos en verde en release; QA sin «→ A» que dependa de WebView | **D10** AccessKit; **D11** SignPath; **D12** copia/rotación de la clave |
| **1.0.0** | publicación | OK explícito | **D14** OK de publicar y de pushear |

Las fases α2 y α3 pueden ir en paralelo (no comparten archivos); α5 puede empezar mientras α4 se
pule (RYP §8 último párrafo). Lo que es «pantalla» espera a lo que es «dato» (OPT decisión 4).

---

## 5. Fase por fase

### 5.0 «0.25 previa» — ✅ 8/8 (2026-11-07)

Items chicos que mejoran la app actual y dejan menos que portar. **No se publican**: quedan en
`dev` y entran a la 1.0. La sesión que los hizo tomó **C114** (los arreglos de seguridad) y
**C115** (el reproductor y el voseo) en `docs/QA.md`; este plan reserva desde C116 y R36 (§12).

| # | Qué | Dónde | Tamaño | Verificación | Estado |
|---|---|---|---|---|---|
| P1 | **Anillo de audio lock-free (SPSC) + prioridad del decodificador** en vez de `Mutex<VecDeque<f32>>` con `try_lock` que devuelve silencio (OPT D1, D2; `player.rs:488`) | `player.rs` | M | cargo test; C115 | ✅ |
| P2 | **`player.json` por ids, solo al cambiar la cola, en otro hilo** (OPT D4, K3: 2,3 MB → ~100 KB; hoy se reescribe cada 20 s) | `player.rs::save/restore` | S | cargo test; C20 sigue; C115 | ✅ |
| P3 | **Restos de voseo** al «tú» (PAR §0 y §28.31: encuadre, grabar atajo, Wallhaven «Probá»/«Elegí», `hotkeys.rs`) | `index.html`, `app.js`, `hotkeys.rs`, `i18n` | S | test de voseo; C115; R35 | ✅ |
| P4 | **Código LAN de 12 caracteres** + **aviso en la PC «El teléfono mandó un enlace»** (SEC §12.1; `service.py:1276`, `home.rs:116`) | motor + `home.rs`/`background.rs` | S | pytest; C114 | ✅ |
| P5 | **Respaldo: vista previa con nombres (carpetas, seguidos, presets) + ajustes que nunca se importan** (`lan_*`/`out_dir`/`musicbrainz`/`lyrics_online`); presets importados con cookies apagadas y `template` que no puede salir de la carpeta (SEC §12.2, §7, §5) | `backup.py`, `mediadl.py`, `app.js` | M | `test_backup.py`; C114 | ✅ |
| P6 | **Redactor con nombres de cookies de Google** + `register_secret` del código LAN (SEC §12.5) | `redact.py` | S | `test_redact.py`; C114 | ✅ |
| P7 | **SECURITY.md al día** (tabla SEC §9 + Deno + UA de Spotify + servidor de casa + «confiamos en los releases» + PATH) | `SECURITY.md` | S | lectura; `export-public.ps1`; C114 | ✅ |
| P8 | **`cryptography` fuera del motor** (OPT G1: 9,5 MB que nadie declara; `xref` de PyInstaller) | `packaging/build-engine.ps1` | S | tamaño del motor en `release.ps1`: 46 → 36 MB | ✅ |

Lo que **no** entró en la previa y sí en la 1.0: `redact` en `media_raw`/`error` (α6 D1), tope al
extraer ffmpeg (α6 D2), `wallpaper_set` solo dentro de la biblioteca (α7 P6); el test de nombres de
archivo hostiles con yt-dlp real (α6 D8).

---

### 5.1 1.0-α0 «Paso cero» — el prototipo con compuertas

**Qué**: una ventana GPUI del tamaño de la barra mini y una «principal» de prueba, en la copia
con `BAKIN_MUTE=1`, que demuestre lo que las investigaciones no pudieron verificar leyendo código
(GPUI «Qué tiene que probar el prototipo (fase cero)»). **Nada de esto es código de producto**:
vive en `desktop/proto/` y se tira después de anotar los resultados en `docs/QA.md` › Budgets y
en este archivo. Sin la compuerta Z-GO cerrada no se empieza α1.

| # | Qué se prueba | Cómo | Tamaño |
|---|---|---|---|
| Z1 | **`gpui-pre` fijado compila y abre** una ventana sin bordes, barra propia, los 8 bordes de resize, snap/flyout de Win11, `show: false` + mostrar tras el primer cuadro (sin destello: GPUI «Transparencia por píxel») | `gpui = { package = "gpui-pre", version = "=0.3.11" }` (o la última al empezar), `default-features = false`; `TitlebarOptions { appears_transparent }`, `on_hit_test_window_control` | S |
| Z2 | **Vidrio, tres modos medidos** (REF «Plan», GPUI prueba 1): `Blurred`/Mica de DWM; frost sobre imagen pre-desenfocada; **capa DirectComposition propia** (`CreateTargetForHwnd(hwnd, FALSE)` debajo del de GPUI) con captura DXGI Desktop Duplication + Dual Kawase a media resolución + rectángulos sucios + tope 30 fps + `WDA_EXCLUDEFROMCAPTURE` solo en la capa (REF «Los trucos» 1–8, «Cuidados»). Medir GPU, CPU, retraso, y que la interfaz transparente se compone encima sin artefactos. Probar `GPUI_DISABLE_DIRECT_COMPOSITION=1` para el modo opaco (OPT B5) | `desktop/proto/glass.rs`; PDH para % GPU; `measure.json` | L |
| Z3 | **PresentMon con el juego del usuario** (OPT N3, C3): sin Bakin / bandeja sonando / mini arriba (translúcido y opaco: ¿sale del Independent Flip?) / ventana grande con Sobrio, Vidrio, Cristal. **Lo corre el usuario** cuando quiera jugar; el protocolo escrito en `docs/QA.md` como escenario manual (R45) | protocolo + planilla en `docs/QA.md` | S (+ tiempo del usuario) |
| Z4 | **Ventana**: topmost en caliente (`SetWindowPos`), click-through por regiones (`SetWindowSubclass` + `HTTRANSPARENT` contra `WS_EX_TRANSPARENT` con `WS_EX_NOREDIRECTIONBITMAP`: GPUI «Click-through»), dos ventanas a la vez, dos monitores con 100 % y 150 %, `focus: false` no roba el primer plano (`GetForegroundWindow` antes/después, TEST §2.3) | `proto/window.rs` | M |
| Z5 | **Input**: `Input` de gpui-kit con teclado español (acentos, ñ, dead keys), IME chino/japonés, emoji, selección y pegado; Tab entre tres controles (`tab_index`) | `proto/input.rs` | S |
| Z6 | **Lista**: `list()` con 5000 filas de alto variable con miniaturas, rueda y touchpad (DirectManipulation de `gpui-pre`); memoria con 500 portadas visibles y **que la LRU libere** RAM y VRAM (atlas `remove`) (GPUI prueba 4; OPT A1, A3) | `proto/list.rs` con un `ImageCache` LRU de 32 MB | M |
| Z7 | **Sistema**: `tray-icon` + `muda` con menú nativo en el loop de GPUI; `global-hotkey` + SMTC (`smtc.rs` ya crea su HWND) desde el mismo proceso; `bakin://` por registro + instancia única por mutex + named pipe; una notificación con AUMID (`show_system_notification` de `gpui-pre`) | `proto/system.rs` | M |
| Z8 | **Sin GPU**: adaptador básico (driver deshabilitado o VM) y por RDP; `gpu_specs().is_software_emulated`; anotar si abre y a cuánto (GPUI «Backend GPU»; R36) | manual, anotado | S |
| Z9 | **Pruebas**: un test de `VisualTestContext` (clic + teclas), la sonda mínima por HTTP (`/tree`, `/screenshot` con `PrintWindow(PW_RENDERFULLCONTENT)` sobre DComp: ¿da imagen o negro?), `first_frame_ms`; Narrador/NVDA sobre la ventana (¿AccessKit paniquea? → `inaccessible()`) (TEST §7 paso 0; GPUI prueba 7) | `proto/tests.rs`, `proto/probe.rs` | M |
| Z10 | **Presupuestos del prototipo**: ventana «principal» con lista de 5000 + 500 portadas + vidrio: < 1 s visible y ≤ 100 MB (GPUI prueba 8); mini vacío ≤ 50 MB y < 300 ms (RYP §8 paso 0) | `measure.json` | S |

**Compuerta Z-GO** (todas; se anota el resultado en `docs/QA.md` › Budgets con fecha):

| Condición | Si falla |
|---|---|
| Z1 abre sin destello y con snap | probar la versión anterior/siguiente de `gpui-pre`; si ninguna, `gpui 0.2.2` + `show: false` y se anota lo que se pierde (a11y, touchpad) |
| Z2: el modo (b) frost se ve como el `material="frost"` de hoy (captura comparada a ojo por el usuario) — ✅ **2026-11-07, el usuario: «se ve básicamente idéntico»** (diferencia media 0,7/255; `desktop/proto/glass/RESULTS.md`) | «Vidrio a gusto» se achica a acrílico de DWM + frost (GPUI «Bloqueantes» 1); H.1 se reescribe |
| Z2: capa (c) compone debajo de GPUI sin artefactos y **cuesta cero con el escritorio quieto** | «Refractar el escritorio» sale de la 1.0 (REF «Plan»: «queda solo en el modo mínimo o se descarta») |
| Z3: con la ventana en Sobrio y con el mini opaco el juego no pierde fps ni Independent Flip | en modo juego, mini opaco y ventana Sobrio **siempre** (OPT B3, C3); si aun así cuesta, el mini se oculta en modo juego |
| Z4: click-through por subclass funciona con DComp | `WS_EX_TRANSPARENT`; si tampoco, el modo gaming del mini usa una ventana `PopUp` opaca aparte |
| Z6: 5000 filas a 60 fps y la LRU baja la memoria al salir de pantalla | sin esto no hay ≤ 100 MB: se revisa el tamaño de miniatura (96 → 64 px) y el tope (32 → 16 MB) antes de seguir |
| Z7: los cinco mecanismos de sistema andan en el loop de GPUI | el que falle se hace con una ventana oculta propia (como `smtc.rs`) |
| Z8: con WARP abre | si no abre: aviso al arrancar «Bakin necesita una tarjeta de video compatible con DirectX 11» y se documenta como requisito (como Zed) |
| Z9: `PrintWindow` da imagen | `GPUI_DISABLE_DIRECT_COMPOSITION=1` en la copia de prueba; si tampoco, capturas solo en la PC del usuario (TEST §8) |
| Z10 en verde | se buscan los MB (OPT A1, A2, A11, A12) antes de α1; la meta de 100 MB no se negocia |
| **D1 tomada**: el usuario eligió el preajuste por defecto viendo Z2 y Z3 | — |

---

### 5.2 1.0-α1 «Cimientos» — 🟡 (A1 ✅, A2 ✅, A3 🟡, A4 ✅, A5 ✅, A6 ✅, A7 🟡, A8 🟡, A11 ✅, A12 🟡; núcleo y GPUI, 2026-11-07)

| # | Ítem | Tamaño |
|---|---|---|
| A1 | ✅ **Workspace nuevo**: `desktop/core/` (`bakin-core`, sin Tauri ni GPUI), `desktop/gui/` (`bakin-ui`, GPUI), `desktop/app/` (bin `bakin`); `desktop/src-tauri/` queda como miembro y **sigue siendo la app instalada**. Perfil release por paquete (OPT A10, M4: `opt-level = "s"` global, `3` para `symphonia-*`, `rubato`, `gpui`, `taffy`, `image`, `zune-jpeg`, `fast_image_resize`; LTO fat, 1 unidad, `strip`). `mimalloc` solo si gana ≥ 3 MB o ≥ 10 % (OPT A12). *Listo cuando*: `cargo build --release -p bakin` abre una ventana vacía. | M |
| A2 | ✅ **`paths`, `migrate`, `meta` portados** a `bakin-core` (RYP §4 filas Paths/Migraciones; §7 regla 1): misma carpeta que Python (test cruzado como `covers.rs::the_cache_name_matches_the_engines`), marco de `migrate.py` con `_v`, `*.before-N.json`, atómico, «más nuevo → no tocar»; `.bakin-meta.json` (`schema` 1). *Chequeos*: `cargo test core::paths::*`, `core::migrate::*` con los fixtures de `tests/`. | M |
| A3 | 🟡 **`lofty` sobre los mismos archivos de prueba que `test_library.py`** y un **script de solo lectura** que compara ids y tags de Python vs Rust sobre la biblioteca real del usuario (`R:\Cosas\Music`; RYP §8 paso 2, §10 «Paridad de datos»). Diferencias aceptadas y documentadas (WMA sin título, ß). *Chequeos*: `cargo test core::tags::*`; R42. | M |
| A4 | ✅ **Tokens y componentes de glass-midas en Rust**: `tokens.rs` generado desde `glass-midas/core/tokens.js` (una sola fuente, PLAN H.1; PAR §0 «Tokens»: grilla de 4 px, tipografía 10–32, radios, colores, `--hit-min` 24 px); componentes base (`Surface` frost/lite/sólido, `Button`, `Chip`, `Segmented`, `Menu`, `Dialog`, `Toast` sobre modales, `Label` con `clipped`, `Input` de gpui-kit envuelto) con **`test_id` obligatorio** (TEST §3.2) y `tab_index` en todo lo interactivo. `test_design.py` sigue chequeando los tokens. | L |
| A5 | ✅ (2026-11-07, C175–C177; ver «Hecho, A5» abajo) **Sonda** (`feature = "probe"`, nunca en `default`; TEST §3.2): `/tree`, `/state`, `/action`, `/invoke`, `/mouse` (PostMessage), `/keys`, `/resize`, `/screenshot`, `/engine`, `/metrics`; token en `%BAKIN_HOME%\probe.json`; solo con `BAKIN_HOME` + `BAKIN_PROBE=1`; `release.ps1` verifica que el exe no contenga `bakin-probe/` y un pytest lo verifica sobre el instalador. `ui-smoke.mjs` gana el cliente `native` con la misma firma que `js()`/`engine()` (TEST §5). | L |
| A6 | ✅ **`bring_to_front()`**: el único sitio que llama `activate_window()` (que inyecta Alt y roba el foco: TEST §0.4, §2.3); solo tras gesto del usuario (bandeja, atajo, segunda instancia) y **nunca con `BAKIN_HOME`**. *Chequeos*: `cargo test` de uso único (grep del árbol) + R40. | S |
| A7 | 🟡 (núcleo ✅ 2026-11-07, C142; `ImageCache` LRU de GPUI ✅ C146; falta el prefetch) **Caché de imágenes LRU** (`ImageCacheProvider` propio, tope 32 MB, libera atlas) y **miniaturas al tamaño en píxeles físicos** por DPI y uso (OPT A1, A2, H1: 96 lógicos, 320 reproductor/SMTC, 420 grilla); decodificar y reducir fuera del hilo de UI, pool de 2, cancelación (OPT A4); prefetch de 2 pantallas (OPT H2). | M |
| A8 | 🟡 (núcleo ✅ 2026-11-07, C143; falta conectarlo a la ventana y Tracy) **Medición**: `measure.rs` con `BAKIN_MEASURE=1` → `measure.json` (OPT N1) y los presupuestos de §2 en `budgets.json`; `tracing` + Tracy solo en debug (OPT N4). | M |
| A9 | ✅ (2026-11-07, C141, en el reproductor actual del shell; falta que la detección de juego de α5 C120 llame a `Player::set_ahead`) **Reproductor a prueba de juego, lo que falta** después de la previa: buffer adelantado por contexto (0,5 s escritorio, 2–3 s juego/batería: OPT D3), sin asignaciones por paquete (D5), `recv()` bloqueante en pausa (C4). | S |
| A10 | **Cadena de suministro antes de sumar gpui** (SEC §12.3, §11): `requirements-engine.txt` con hashes + `--require-hashes` en CI y `release.ps1`; `pip-audit` y `cargo audit`/`cargo deny` en el job `test`; acciones de GitHub por SHA; confirmar required reviewers del environment `release`. **✅ 2026-11-07** (C135): `packaging/requirements-engine.txt` (8 paquetes, todos los sha256 de PyPI) con `--require-hashes` en los jobs `test` y `build` y en `build-engine.ps1` (que además rechaza un .venv con otras versiones: `check_pins.py`, así lo cubre `release.ps1`); `pip-audit` y `cargo audit` en `test` (solo RUSTSEC-2024-0429 ignorado, con el motivo); las 9 acciones por SHA con el tag en comentario. **Falta**: confirmar los required reviewers del environment `release` en GitHub (no se ve desde el repo); `cargo deny` queda para cuando entre gpui. | M |
| A11 | ✅ **Reducir movimiento y modo sin animación**: `SPI_GETCLIENTAREAANIMATION` leído una vez (GPUI «Animación»), `BAKIN_NO_ANIM=1` para capturas; animaciones 150–250 ms, ninguna en bucle (OPT A6). | S |
| A12 | 🟡 (archivo + importación desde la app actual ✅ 2026-11-07, C144; falta que lo use la ventana nativa) **Estado de la interfaz en archivo**: `ui-state.json` del shell reemplaza al `localStorage` del WebView (PAR §27.10: `bakin.view/tabs/side/hub/recent/skip/compact/lock/seenVersion/ly-asked/lang/wh.*/mini.*`); se importa **una vez** desde el WebView2 existente (leer su `localStorage` por CDP en la copia de prueba no sirve para el usuario: se exporta desde la app actual al cerrar, en un ítem de la previa si hay tiempo, o se acepta perder esas preferencias en la 1.0 y se anota en Novedades). | S |

**Hecho (2026-11-07, sin GPUI):**

* **A1 🟡**: `desktop/Cargo.toml` es el workspace (`src-tauri` + `core`), con el perfil release
  (LTO fat, 1 unidad, `opt-level = "s"`, `3` para `symphonia-*`, `rubato`, `image`, `zune-jpeg`;
  `gpui`, `taffy` y `fast_image_resize` se suman cuando entren). `Cargo.lock` pasó a `desktop/`;
  la salida sigue en `desktop/src-tauri/target` (`desktop/.cargo/config.toml`), así
  `ui-smoke.ps1`, `release.ps1`, `release.yml` y `npx tauri build` no cambian de rutas.
  `release.yml` corre `cargo test --locked --workspace` y cachea `desktop -> src-tauri/target`;
  `notices.py` arranca de `bakin-desktop` (en un workspace `resolve.root` es null). `src-tauri`
  todavía **no** depende de `bakin-core` (sin cambio de comportamiento). Falta: `desktop/ui`
  (`bakin-ui`) y `desktop/app` (bin `bakin`), con GPUI.
* **A2 ✅**: `bakin-core::{paths, ids, migrate, meta, pyjson}`. `media.json` está registrado
  pero su paso (`clean_preset`) sigue siendo del motor (`Step::Engine`): un `media.json` v0 se
  deja para que el motor lo migre; se porta cuando el archivo pase al shell (α5). Los escritores
  de Rust escriben JSON byte a byte como Python (orden de claves, `repr` de floats, CRLF en
  Windows). Pruebas cruzadas: fixtures en `tests/fixtures/core` (los genera
  `make_fixtures.py`) + `tests/test_core_parity.py`, que corre `bakin-core-probe` junto a Python.
  QA **C130**.
* **A3 🟡**: `bakin-core::tags` con `lofty` 0.25 da lo mismo que `audiotags.read` en los fixtures
  (bitrates calculados como mutagen); WMA es la diferencia aceptada. `packaging/compare-tags.py`
  (solo lectura, imprime conteos) está listo; **falta que el usuario lo corra sobre
  `R:\Cosas\Music`** y anotar el resultado. QA **R42**.
* **A7 🟡 (parte del núcleo ✅)**: `bakin-core::thumbs` hace lo que `library.thumb_file`, en la
  **misma caché y con la misma clave** (`sha1("path|size|mtime|px")`): Rust usa las miniaturas que
  ya hizo Python y al revés (test cruzado `test_live_thumbnails_match_python_and_share_the_cache`:
  mismo nombre, mismo tamaño y < 4/255 de diferencia media en JPEG/PNG/WebP sintéticos y tapas
  sintéticas embebidas en MP3/FLAC/M4A). `Size::Fit(px)` = la caja de Python (recorte cuadrado de
  portadas 16:9, JPEG q88 portadas / q82 fotos, nunca agranda, una más chica sale de la 320/420
  ya hecha); `Size::Fill(w, h)` nuevo para los mosaicos 16:9 (clave `…|WxH`, Python nunca la
  pide). Tamaños por uso en píxeles físicos (`size_for`): fila 36 lógicos × escala, grilla
  224×126 × escala, reproductor/SMTC 320 (RESULTS de Z6: 36 y no 96). Portada de canción desde
  los tags con `lofty` (como `audiotags.cover`). JPEG reducido al decodificar (escala IDCT de
  `jpeg-decoder` con el mismo factor que el `draft` de PIL, así el tamaño final es idéntico) +
  `fast_image_resize` (Catmull-Rom = bicúbico de PIL); `image`/zune-jpeg para lo demás; límite
  anti-bomba como PIL. `Pool`: 2 hilos *below normal*, lo más nuevo primero, `Ticket::cancel`.
  `prune`: tope 300 MB (baja al 90 %), LRU por última vez usada (una miniatura usada se «toca» a
  lo sumo una vez por día), huérfanas fuera (claves que ningún archivo vivo puede tener, con 1 h
  de gracia); solo borra `thumbs/<xx>/<40 hex>.jpg`. **Medido** (`packaging/bench-thumbs.py`,
  imágenes sintéticas, un hilo, mejor de 5, ms PIL 13 → Rust release): 4K JPEG 24,5–37 → 30,6–35,7
  (0,8–1,0×); 1080p JPEG 6,4–16,2 → 7,9–14,0 (0,8–1,2×); tapa 1280×720 3,1–10,6 → 3,7–7,6
  (0,8–1,4×); tapa 640 1,5–6,4 → 1,7–7,1 (0,9–1,3×); PNG 1080p 22–27 → 19–21 (1,2–1,3×); **WebP
  1080p 57–62 → 116–121 (0,5×)**. O sea: **a la par de PIL, no 5–10×** (la suposición de OPT E4 no
  se cumple: libjpeg-turbo y libwebp son C con SIMD); la reducción al decodificar vale ~2× (4K → 36
  px con zune a tamaño completo: 57,6 ms). Lo que se gana es no despertar al motor ni pasar por
  Python y el tamaño exacto. **Falta** (lado GPUI, `desktop/ui`): el `ImageCache` LRU de 16–32 MB
  con `drop_image`, prefetch de 2 pantallas (H2) y llamar a `prune` (al arrancar, en segundo
  plano, con `live_keys` del índice de α3). QA **C142**.
* **A8 🟡 (parte del núcleo ✅)**: `bakin-core::measure`: con `BAKIN_MEASURE=1` **y** `BAKIN_HOME`
  (solo copias de prueba) escribe `measure.json` cada 10 s y al salir: `first_frame_ms`
  (`measure::first_frame()`, desde la creación del proceso según Windows), `library_ready_ms`,
  `frame_p50/p95_ms` y `scroll_frame_p50/p95_ms` (`frame(cpu)` / `scroll_frame(cpu)`, histograma de
  0,1 ms), `idle_frames_per_min` y `gpu_idle_pct` (ventanas de 10 s sin `input()`), working set
  privado por proceso del árbol de Bakin (como `usage.rs`), CPU % de la máquina y GPU % por PDH
  `\GPU Engine(*)\Utilization Percentage` filtrado por pid (suma por tipo de motor, el más
  ocupado, como el Administrador de tareas). Sin la variable, cada llamada es un no-op.
  `budgets.json` tiene todas las claves de §2: las nuevas `warn_only` + `native: true`, y
  `native_max` para las que ya existían (`window_open_mb` 100, `tray_music_mb` 20) sin cambiar lo
  que la app de hoy tiene que cumplir; `test_budgets.py` lo compara con esta tabla.
  `ui-smoke.mjs` tolera claves que no conoce y lista al final las que no mide («llega con la
  ventana nativa»; **sin correr**: solo `node --check`). **Falta**: que la ventana GPUI llame a
  `first_frame`/`frame`/`input`, `tracing` + Tracy en debug (N4) y que el smoke lea
  `measure.json`. QA **C143**.
* **A12 🟡 (archivo e importación ✅)**: `bakin-core::ui_state`: `ui-state.json` (`_v` 1, registrado
  en `migrate`), `values` = las 25 claves de PAR §27.10 sin el prefijo `bakin.`, escritura atómica
  y solo si cambió, `Store` con *debounce* para la ventana nativa; un archivo de una versión más
  nueva se lee y no se pisa. **Importación desde la app de hoy**: `app.js` manda esas claves (y
  ninguna otra) con el comando `ui_state_import` a los 30 s, cada 5 min y al ocultarse la página,
  solo si cambiaron; el shell (que ahora depende de `bakin-core` sin features: ni lofty ni
  imágenes) descarta cualquier otra clave, valores que no sean texto o de más de 16 KB; la mini no
  puede llamarlo. Así, cuando llegue la 1.0, las preferencias del usuario ya están en el archivo.
  **Falta**: que la ventana nativa lo lea/escriba con `Store`. QA **C144**.

**Hecho (2026-11-07, el lado GPUI):**

* **A1 ✅**: dos miembros más del workspace: `desktop/gui/` (`bakin-ui`, lib) y `desktop/app/` (bin
  `bakin`). Carpeta `gui/` porque `desktop/ui/` es la interfaz web de la app instalada. Fijados
  `gpui = { package = "gpui-pre", version = "=0.3.11" }` + `gpui-pre-platform =0.3.11` +
  `gpui-kit =0.9.0` (con `default-features = false`; gpui-kit vuelve a prender los de gpui, como
  vio Z1), `windows 0.62` (el mismo de gpui-pre-windows y de src-tauri). Perfil: `opt-level = 3`
  también para `gpui-pre`, `gpui-pre-windows` y `taffy`. `cargo build -p bakin` abre la ventana
  vacía: sin marco, barra propia (–, □, ✕, arrastre, 8 bordes y el flyout de snap los da Windows
  por las áreas de control: Z1), fondo procedural estático y una tarjeta de frost. `src-tauri`
  sigue compilando y con sus tests en verde. Lockfile: el resto de las versiones quedaron igual
  salvo `toml 0.8.2`, `toml_datetime 0.6.3` y `proc-macro-crate 2.0.2`, que se unificaron con las
  más nuevas que trae gpui. **Números (release, ventana vacía 1000×700)**: primer cuadro
  146–164 ms desde `main`, 25,8 MB privados; la galería 175 ms y 27,2 MB; exe 16,9 MB (QA › Budgets).
  **Hallazgo**: con `show: false` GPUI guarda el lugar y el tamaño pedidos y solo los aplica en
  `activate()` (la llamada que roba el foco); mostrarla a mano la deja en el lugar y tamaño por
  defecto de Windows (seguramente la «ventana negra» de Z6). Por eso las ventanas abren con
  `show: true, focus: false` (GPUI usa `SW_SHOWNOACTIVATE` y dibuja el primer cuadro dentro de
  `open_window`); el «mostrar sin activar» del prototipo queda para volver de la bandeja.
* **A4 ✅**: `desktop/gui/src/tokens.rs` lo genera `packaging/gen_tokens.py` desde glass-midas
  (`core/tokens.js` + el `:root` de `components/css/base.css`: tinta, rellenos de chip, tinte del
  frost) y `desktop/ui/tokens.css` (104 constantes: px lógicos, factores, colores 0xRRGGBBAA; las
  sombras `--gm-rim/lift/focus` las dibujan los componentes). `test_design.py` falla si está viejo.
  Componentes (`bakin_ui::components`): `Surface` (frost = el pedazo del fondo pre-desenfocado bajo
  ella + tinte + borde + sombra, con `paint_image` sobre la imagen entera: sin recortes por panel;
  lite; sólido), `Button`, `Chip`, `Segmented`, `Menu`, `Dialog` (modal, trampa de foco, Esc y el
  velo cancelan, entra subiendo una vez), `Toast` (sobre el diálogo, 5–9 s), `Label` (corta con «…»,
  `clipped` medido con el texto real contra sus límites, tooltip con el texto entero), `TextField`
  (el `Input` de gpui-kit con el aspecto de `.gm-input`; **gpui-kit 0.9.0 guarda `Input::tab_index`
  y nunca lo aplica**: se pone en su focus handle). `test_id` y `tab_index` van en el constructor
  (no se pueden olvidar); `test_id` = id del elemento = AutomationId de UIA = clave del registro
  (`bakin_ui::registry`: id, rol, límites, tab, foco, `clipped`, que la sonda servirá en A5). Los
  botones de la barra de título no son paradas de Tab (Alt+Espacio y Alt+F4, como cualquier
  ventana). `bakin --gallery` los muestra a todos. D13 (`glass-midas-gpui` en el repo de
  glass-midas) sigue pendiente: hoy viven en `bakin-ui`.
* **A4, el resto del kit ✅ (2026-11-07, C148, C149)**: en `bakin_ui::components`, un archivo por
  componente: `Select` (lista sobre vidrio frost con teclado de gm-select), `Slider` (la barra fina
  del reproductor: pista de 4 px, perilla de 12 px, el valor bajo el puntero, pasos con flechas,
  RePág/AvPág, Inicio/Fin), `Toggle`, `Check` (con «algunos»), `ToggleRow`, `Quantity`, `Field` /
  `InputGroup` / `FieldLabel`, `Badge`, `Meter` (el indeterminado quieto: nada en bucle, A11),
  `Tabs`, `Search` con resultados, `Popover`, `Tooltip` (`hint()`: los `title` de la web),
  `StatGrid`, `EmptyState`, `Note`, `Log`, `ActionBar` + `IconButton`, `Link` / `CodeInline` / `Kbd`,
  `ScrollArea` (la barra fina en su columna) y el borde de la ventana (`window::quiet_border`,
  `DWMWA_BORDER_COLOR` rgb(42, 44, 50) como la app Tauri; los bordes de cambio de tamaño siguen
  siendo de Windows). Todos con `test_id`, `tab_index` si se usan, ≥ 24 px, textos con «tú» y una
  muestra en `bakin --gallery` (`kit_gallery.rs`). **Comparados con la web**: cada muestra se captura
  nativa (`bakin --kit-shots`: ventana propia fuera de la pantalla y sin foco; el puntero y el foco
  se simulan dentro de ella) y en Edge headless (`desktop/gui/reference/<nombre>.html`, glass-midas
  y `tokens.css` tal cual + las reglas de `app.css` de ese componente) en los mismos estados;
  `desktop/gui/reference/compare/*.png` lado a lado y `diff.json`: entre 0,02 % y 6,4 % de píxeles
  distintos, casi todo suavizado de texto; lo que no puede coincidir (indeterminado, `title`,
  `mix-blend-mode`, subrayado) en `RESULTS.md`. Al comparar se corrigió lo base: letra **Segoe UI
  Variable Text** (la de `app.css`) con la altura de línea de Chromium, el anillo de foco como aro
  (la sombra de GPUI se veía como relleno blanco sobre los rellenos translúcidos), el borde/gota
  sin agrandar 2 px, el `Chip` a 2,5em y el `Segmented` frost. Capa 1: `cargo test -p bakin-ui
  --test kit` (11 pruebas: ids, 24 px, teclado de cada control, Escape cierra lo que flota, el foco).
  Hallazgo de la web: los sliders del reproductor no muestran el foco (C149).
* **A6 ✅**: `bakin_ui::window::bring_to_front(window, Gesture)` es el único que llama
  `activate_window`; con `BAKIN_HOME` solo muestra sin activar. Un test recorre `desktop/{gui,app,core}`
  y falla si aparece otra llamada a `activate_window`, `SetForegroundWindow`, `SetActiveWindow`,
  `SendInput` o `SetCursorPos` (src-tauri queda fuera: usa `set_focus` de Tauri y se borra en β).
  QA **R40**.
* **A7 🟡 (parte GPUI)**: `bakin_ui::images`: una `ImageCache` para toda la app, tope 16 MB, LRU
  que nunca saca lo que está en pantalla y saca del atlas lo que desaloja (`drop_image`), `clear`
  al cerrar a la bandeja (`shell::close_to_tray`, que α2 conecta al ícono); fuentes solo
  `bk://<clave>/<w>x<h>` en píxeles físicos (`images::thumb` lo calcula con la escala), cualquier
  otra cosa se rechaza; 2 hilos bajo normal, LIFO, cancelación a los 2 cuadros. **Stub**: la
  fuente de miniaturas es `GeneratedThumbs` (muestras dibujadas en código) hasta que
  `bakin-core::thumbs` (otra sesión) dé los archivos; falta también el prefetch de 2 pantallas.
  QA **C146**.
* **A11 ✅**: `bakin_ui::motion`: `SPI_GETCLIENTAREAANIMATION` leído una vez, `BAKIN_NO_ANIM=1` lo
  apaga; duraciones fijadas a 150–250 ms; `fade_in`/`rise_in` de una vez; un test busca
  `.repeat()` en el crate. QA **C147**.
* **Pruebas**: `cargo test -p bakin-ui` (capa 1, `TestAppContext`/`VisualTestContext`, sin GPU):
  ids y tab en todo lo interactivo y ≥ 24 px, Tab en el orden de los `tab_index`, la etiqueta larga
  `clipped` y la corta no, clic y Enter/Espacio, diálogo modal con el aviso encima, menú, caché con
  tope y `clear`, originales rechazados, fondo construido al tamaño. QA **C145** (C145–C147 son los
  primeros libres después de C141: A4, A7 y A11 no tenían número reservado; A6 usa R40).

**Hecho (2026-11-07, A5: la sonda y el cliente `native` del smoke):**

* **La sonda** (`bakin_ui::probe`, `feature = "probe"` en `bakin-ui` y `bakin`, nunca en `default`;
  todo el módulo bajo `#[cfg(feature = "probe")]`): arranca solo con `BAKIN_HOME` + `BAKIN_PROBE=1`;
  HTTP/1.1 con `std` (sin dependencias de red nuevas) en `127.0.0.1:0`, token de 32 bytes de
  `getrandom` en `%BAKIN_HOME%\probe.json`; 401 sin token o con uno malo (comparación de largo fijo),
  403 con un `Host` que no sea loopback. Los pedidos llegan al hilo de UI por un canal (`cx.spawn`) y
  contestan **después de un cuadro dibujado** (dos `on_next_frame`: GPUI corre esos callbacks antes
  del dibujo de su tic). `/tree` (el registro: id, rol, nombre, texto, límites lógicos y físicos,
  `visible` = dentro de la máscara de recorte y de la ventana, `enabled`, `focused`, `clipped`,
  `tab_index`), `/state` (ventana, foco, diálogos, `problems`, vigía del primer plano, lo que las
  vistas publican con `probe::publish`), `/action` (`build_action` + `dispatch_action`), `/invoke`
  (clic dentro de GPUI: `dispatch_event` de move/down/up en el centro, como `simulate_click`),
  `/mouse` (`PostMessageW` a nuestro HWND: move, click, right, wheel; nunca `SendInput`), `/keys`
  (`dispatch_keystroke` + su `KeyUp`: Enter/Espacio clickean), `/resize` (hallazgo 2),
  `/screenshot` (hallazgo 3), `/engine` (la lista `ENGINE_METHODS` del shell **leída de
  `src-tauri/src/lib.rs` al compilar**: nunca permite más; sin motor nativo todavía contesta 503),
  `/metrics` (`first_frame_ms`, cuadros, `gpu_specs`, MB del árbol con
  `bakin-core::measure::sample_once` y el `measure.json` entero con `BAKIN_MEASURE=1`), `/quit`.
  **Problemas**: panic hook + un `log::Log` que junta los `error!` (así registra GPUI sus `log_err`);
  se ignoran el aviso de la capa de depuración de D3D (solo en debug, sin «Herramientas de
  gráficos») y lo que provoca la propia sonda (`gpu_specs` busca el dll de AMD). Al arrancar manda
  la ventana al fondo del orden Z (`SWP_NOACTIVATE`): nunca tapa un juego. `bakin` ahora llama
  `measure::start_from_env` y `first_frame` (parte de A8).
* **Release**: perfil de cargo propio `smoke` (hereda `release`, sin LTO fat, incremental: se mide
  código de release) en `target\smoke`, así un exe con sonda nunca queda donde `release.ps1` y el
  instalador lo buscan. `release.ps1` compila `bakin` sin la feature y falla si `bakin.exe` o
  `bakin-desktop.exe` contienen `bakin-probe/` (el `Server` de cada respuesta); además saca
  `BAKIN_NATIVE` antes del smoke web. `tests/test_probe_release.py`: la feature fuera de `default`,
  el `cfg`, el perfil, el marcador en ningún exe de `target\release` y **sí** en el de
  `target\smoke` (control positivo); un cargo test verifica que ningún fuente fuera de `probe/`
  nombra el marcador.
* **El smoke**: `ui-smoke.ps1 -Native` (o `BAKIN_NATIVE=1`) compila `bakin --features probe
  --profile smoke` y corre `node ui-smoke.mjs native …`; el bloque nativo va antes de `attach()` y
  termina el proceso (el smoke web no cambia: solo `budget()` acepta un presupuesto alternativo).
  Cliente `native` con la forma de `js()`/`engine()` (`tree`, `state`, `action`, `invoke`, `mouse`,
  `keys`, `resize`, `screenshot`, `engine`, `metrics`). Abre la principal y la galería, cada una con
  su `BAKIN_HOME`, sin foco, 1100×720 en el segundo monitor, y las cierra con `/quit`. 15 checks
  (C175–C177): token y Host, lista del motor, primer plano nunca nuestro, captura no negra (y la de
  un control, recortada), presupuestos (`first_frame_ms` en aviso, `window_open_mb` con su
  `native_max` de 100), nombre y ≥ 24 px, Tab en orden y Shift+Tab, invoke/mouse/teclas y un diálogo
  que Escape cierra, sin texto cortado a 1280/980/720 × 820 (en la galería la etiqueta larga **tiene**
  que salir cortada: DirectWrite real) y sin pánicos. **Corrida en esta PC** (RX 9060 XT, 100 %):
  17/17 ok; primer cuadro 183 ms, 31 MB, sonda lista en 546 ms (fría) / 266 ms; el primer plano
  nunca fue nuestro.
* **Hallazgos**: (1) **con nada enfocado, Tab no hacía nada**: GPUI despacha la tecla en la raíz de
  la ventana, fuera del contexto «Root» de gpui-kit que la enlaza; `shell::Frame` ahora tiene su
  `FocusHandle` y lo enfoca al abrir (dentro de la ventana, no el foco del sistema). (2) **El
  `Window::resize` de GPUI llama `SetWindowPos` sin `SWP_NOACTIVATE`** (activaría la ventana): la
  sonda usa el suyo con `NOACTIVATE | NOZORDER`, y desde fuera del hilo de UI (el `WM_SIZE`
  sincrónico llegaría con la ventana prestada y GPUI lo perdería). Ninguna pantalla debe usar
  `Window::resize` (para α2). (3) **`PrintWindow(PW_RENDERFULLCONTENT)` da imagen siempre**: con
  `show: true` y con la ventana oculta + mostrada a mano, con y sin DirectComposition, en debug y con
  el release de `proto/list`, desde el propio proceso y desde otro, con la ventana al fondo y tapada;
  con flags 0, negro siempre. El negro de Z6 no se reproduce: lo más probable es que se capturó la
  ventana `show: false` mostrada a mano (que en Z6 nunca llegaba a presentar) o con flags 0. Para que
  sea confiable: siempre `PW_RENDERFULLCONTENT`, después de un cuadro dibujado, recortado al área de
  cliente, 409 si la ventana está oculta o minimizada y un reintento tras otro cuadro si sale negra;
  Windows.Graphics.Capture no hace falta. (4) El botón deshabilitado sigue siendo parada de Tab (en
  la web no lo es): queda para los componentes.

**Hecho (2026-11-07, la checklist de componentes: `docs/research/2026-11-07-componentes-1.0.md`,
QA C180–C185):**

* **Las filas ⚠️, nativas** (`bakin_ui::bakin`, en `bakin --gallery bakin` y `--piece`, comparadas con
  la web como las demás; números y lo que no coincide en `RESULTS-bakin.md` › «Segunda tanda»): visor
  de fotos, Wallhaven en filas justificadas (`justify` = el flex-wrap de la web), la cola que se
  reordena arrastrando (línea verde donde cae) **y con Alt+↑/↓ / Supr** (la web no tiene teclado
  para eso), el anillo de descargas con su número (quieto sin total: A11), el banner de pausa (sin
  «Seguir ahora» tras un 429 / control anti-bot / fuera de horario), la fila del catálogo y sus
  mosaicos, la fila de Spotify con «Otro…» (el `Select` del kit), la zona de soltar de Convertir, la
  portada de reemplazo, «Ver el registro»; en el kit: `PasswordField` (enmascarado, con ojo para ver
  la clave) y `Toasts` (acción, `key` que actualiza en el lugar, máximo 3).
* **Placeholders fuera**: las piezas usan `Check` (forma `mark()` en filas y mosaicos), `Slider`
  (ahora también vertical, banda A–B, clic derecho, `dim`) y `Toggle` del kit; el `Menu` base tiene
  ítems deshabilitados, ✓, «elegido» y segunda línea, y es el de clic derecho, «Aleatorio ⌄» y «+».
* **El bug de Enter** («C175 nativo … Enter: Clics: 2»): no era un doble clic. El clic anterior ya
  dejaba el foco en el botón, el check tabulaba para buscarlo y se rendía a los 20 Tab (la galería
  tiene ~60 paradas), así que Enter caía en otro control. El check arranca del foco actual y da una
  vuelta como mucho; `tests/keys.rs` prueba que Enter y Espacio disparan **una** vez (botón, chip,
  Check y cada parada de cada pieza: el viejo `Toggle` provisorio sí disparaba dos).
* **Dos garantías** pedidas por el usuario: (1) el smoke nativo recorre con Tab la ventana principal
  y las dos galerías y falla si una parada no muestra el anillo (`/ring` de la sonda: los píxeles que
  cambian alrededor cuando se va `:focus-visible`) o queda fuera de la vista (C182); (2) una prueba
  falla si una casilla en cualquier lado no es el `Check` del kit (C181).
* **Cursores**: los pone el overlay del registro a todo control que se registra (mano; ↔/↕ en
  sliders; I en campos; mano abierta en la cola), así ninguno puede quedar sin (C183).
* **Encontrado de paso**: la galería de componentes no hacía scroll (la columna crecía con el
  contenido); Tab entraba en controles fuera de la vista (`follow_focus` en las áreas con scroll, y
  la letra centra la línea a la que llega Tab); «Seleccionar todo» nunca mostraba su anillo (su
  `focus_handle` era otro: `Check::concealed`); los ítems de menú marcaban el foco con un 6 % de
  blanco (ahora un anillo interior); tras cerrar un diálogo el foco quedaba en nada y Tab no hacía
  nada (el marco lo retoma); los controles deshabilitados del kit se registraban habilitados. Una
  corrida del smoke vio una vez la ventana de prueba en primer plano (110 de 177 muestras) y no se
  repitió; el vigía ahora dice durante qué pedido pasó (`first_owned_during`).

**Compuerta α1**: `cargo test` del workspace en verde; ids y tags idénticos a Python sobre los
fixtures; la sonda responde en la copia y **no está** en el exe de release; `budgets.json` tiene
las claves nuevas (en aviso hasta que haya pantalla).

---

### 5.3 1.0-α2 «Mini» — la primera pantalla — 🟡 (M1 ✅, M2 ✅, M3 ✅, M4 ✅, M5 ✅; compuerta medida, falta D4; 2026-11-09)

La mejor primera pantalla (TEST §5 orden sugerido, RYP §8 paso 1): chica, sin listas largas, ya
medida (46 MB, 218 ms), y es la mayor queja histórica del usuario (0.24).

| # | Ítem | Tamaño |
|---|---|---|
| M1 ✅ | **Mini en GPUI con paridad total con PAR §11**: ventana transparente sin sombra, abre abajo a la derecha con 24 px o donde estaba (`mini.json`, `remember`); layouts `bar` 420×64, `card` 160–400 cuadrada con grip de esquina, `info` 340×56 (solo modo gaming); «Nada sonando»; portada del caché (nunca despierta al motor); ⏮/⏭ clic = ±N s (`skip` compartido), clic derecho = tema; Espacio; **rueda = volumen** con «Volumen {pct} %» 1,2 s; ⋯ con «Siempre encima», «Ver como tarjeta»/«Ver como barra», «Modo gaming», `hr`, «Cerrar y seguir en la bandeja» (último), menú en espacio que la ventana crea; **modo gaming** con la pregunta de una sola vez («Modo gaming — Los clics van a pasar a lo que está detrás. Para volver: Ctrl+Shift+G o el ícono de Bakin en la bandeja.»), click-through por subclass (Z4), borde punteado; atenuarse (`dim`); Esc / doble clic / ⤢ vuelven a la ventana grande; progreso a 1 Hz (OPT C2); opaco sobre juego si Z3 lo pidió. **Hecho** (`bakin --mini`; `gui/src/mini/`, `app/src/mini.rs`): ventana `PopUp` (sin barra de tareas ni sombra) transparente alrededor de sus formas redondeadas, abierta sin activar. **Desvíos**: el click-through es `WS_EX_LAYERED \| WS_EX_TRANSPARENT` de ventana entera (Z4 midió que la subclass no le pasa los clics a otra app); la tarjeta muestra **en reposo** la línea de la letra que suena (M2); «opaco sobre juego» espera a Z3/C120 (α5): el mini ya es opaco salvo sus esquinas; Ctrl+Shift+G llega con los atajos globales (β, C127): hoy se vuelve desde la bandeja. Con la sonda, la copia de prueba nunca queda «siempre encima» (nunca sobre un juego). | L |
| M2 ✅ | **Letras locales en Rust** (`lyrics.find` + `parse_lrc`; RYP §4 «Letras locales») para la tarjeta. **Hecho**: `desktop/media/src/lyrics.rs`, con los casos de `tests/test_lyrics.py` (C193). | S |
| M3 ✅ | **Estado del reproductor sin JSON** (OPT D6): la UI lee atómicos/`watch` del `player`; el evento `time` desaparece; SMTC igual. **Hecho**: el reproductor, SMTC y las portadas del caché pasaron a la crate `desktop/media` (`bakin-media`, sin Tauri), que usan los dos binarios; `Live` (atómicos + `watch`), `Player::post`, `Options { time_events }` (la app de Tauri sigue con su evento `time`; el binario nuevo no lo tiene). El shell de Tauri, sin cambios de comportamiento: cargo test + smoke web `reproductor\|C94\|C36\|C9` en verde (C192). | M |
| M4 ✅ | **Bandeja desde el binario nuevo** (`tray-icon` + `muda` en el hilo del loop; GPUI «Bandeja»): menú de PAR §23 con los mismos textos y habilitaciones; click izquierdo abre; i18n desde `core::i18n`. **Hecho** (C191): los eventos llegan a una tarea de GPUI por un canal (nada sondea). Los textos en inglés (del mini y de la bandeja) salen de `core::i18n` (la tabla de en.js). **Desvío**: «Pausar/Reanudar descargas» y los fondos esperan a α5/α7. | M |
| M5 ✅ | **Capa 1 + capa 2 + 3 goldens**: tests de tamaños, ⋯, transparencia al mouse, posición recordada (`clamp_to_monitors` de H.4); los 8 checks del mini (C36, C41, C60, C61, C67, C68, C77, C107) pasan al cliente `native` **el mismo día, con el mismo número**; goldens bar/card/info al 100 % con vidrio sólido (TEST §3.3). **Hecho**: `gui/tests/mini.rs` (capa 1, reproductor falso); en `ui-smoke.ps1 -Native` el bloque del mini con los mismos nombres y números (C36, C41, C60, C61, C67, C68, C77, C107) más C116, C190–C193, C176, C182, C183; goldens `packaging/goldens/mini-{bar,card,info}.png` (ΔE ≤ 16, ≤ 0,5 % de píxeles; `BAKIN_GOLDEN_UPDATE=1` los rehace). La sonda suma `/mouse` `double` y `leave`, y las acciones `mini::*` (`HoverOn`/`HoverOff`: un mouse posteado no sostiene el hover de Windows con el puntero real en otro lado). | M |

**Compuerta α2**: C116 en verde; `mini_mb ≤ 45`, `first_frame_ms < 250`, `idle_frames_per_min
≤ 5`, 0 % CPU; sin ningún `msedgewebview2` nuevo; letras en tarjeta; **D4: el usuario lo aprueba
a la vista** (lo prueba como copia aparte, con sonido, con su música apuntada en solo lectura; el
Bakin viejo cerrado mientras tanto, por la regla de un escritor).

**Medido (2026-11-09, release con LTO, copia de prueba, un tema en pausa)**: `mini_mb` **22–26 MB**
(≤ 45 ✅; 26 con `BAKIN_MEASURE`), `first_frame_ms` **112 ms** desde que arranca el proceso (< 250 ✅),
quieto **0 cuadros por minuto** (≤ 5 ✅; tocando: uno por segundo), CPU quieto **0,04 %** de la
máquina (0,2 s en 30 s: lo mismo que la ventana principal vacía, el piso de GPUI ✅), ningún
`msedgewebview2` ✅, letra en la tarjeta ✅, C116 y el smoke nativo entero en verde. Hallazgo: una
portada que no se puede hacer (un tema sin tapa) re-dibujaba la ventana sin fin (~2 % de un núcleo);
la caché de imágenes ahora recuerda los fallos (`images.rs`). **Falta D4**: el usuario lo prueba a la
vista con `.\packaging\try-mini.ps1 -Music '<su carpeta de música>'` (copia aparte en
`%LOCALAPPDATA%\BakinMiniTry`, con sonido, la música solo se lee; pide cerrar el Bakin instalado;
«Salir de Bakin» en la bandeja la cierra; `-Reset` borra la copia).

---

### 5.4 1.0-α3 «Índice y arranque sin motor» (= 0.19.1) — 🟡 (I1 ✅, I2 ✅, I3 ✅, I4 ✅, I5 🟡, I9 ✅, I10 ✅; I6–I8 esperan la ventana nativa; 2026-11-09)

| # | Ítem | Tamaño |
|---|---|---|
| I1 | ✅ (2026-11-09, C200, C201; ver «Hecho, α3» abajo) **`core/index.rs`**: `Vec<Item>` en memoria + caché persistente; ids `dir:<sha1(path.lower())[:12]>` y `col\|rel` idénticos (RYP §7 regla 2); escaneo incremental por `(size, mtime)` con `walkdir`, 2 hilos a prioridad baja (OPT E2); rutas de red/USB en su hilo con timeout y «no disponible» (E7); paginado y filtros de `library_items`/`libFilters` (PAR §5.3: páginas de 60, orden, scope, kind, tags, color, orientación, resolución, `low_quality`). **D5 (técnica)**: si con 3500 archivos el arranque en memoria con caché `bincode` da < 300 ms, no hay SQLite (RYP §6 go/no-go); si no, `rusqlite` WAL con escrituras incrementales (OPT E1). | XL → I1a memoria + caché, I1b consultas y filtros, I1c `audio-tags.json`/`imageinfo.json` importados una vez |
| I2 | ✅ (A7, C142; el índice lo usa para las páginas y las portadas; `covers.rs` sigue con su copia hasta I6) **`core/thumbs.rs`**: `zune-jpeg` con reducción por DCT + `fast_image_resize`, **mismo caché `thumbs/<sha1>`** (nada se regenera), 2 hilos; poda a ~300 MB y borrado de huérfanas (OPT E4, E5); `covers.rs` pasa a usarlo. | M |
| I3 | ✅ (2026-11-09, C202) **`imageinfo` + color dominante** desde la miniatura, en el escaneo (OPT H4; RYP «Dimensiones»). | S |
| I4 | ✅ (2026-11-09, C202; «Volver a bajar» lo encola el motor con `keep_meta` y el shell borra la entrada del meta) **`core/trash.rs`**: `IFileOperation` con `FOF_ALLOWUNDO`, índice `$I` del `$Recycle.Bin` portado con `BAKIN_FAKE_BIN`; «Eliminadas» con «Restaurar», «Quitar de la lista», «Volver a bajar» (PAR §5.5; esta última encola vía motor hasta α5). | M |
| I5 | 🟡 (2026-11-09, C200; `library_overview` ✅; de `music_overview` solo los conteos que no necesitan reproducciones, `Index::music_counts`: playlists, mixes y escuchadas vienen con core::music en α4) **Favoritas, tags, eliminadas** desde `.bakin-meta.json` (la verdad sigue en el meta, RYP §6); `library_overview`/`music_overview` en Rust. | M |
| I6 | **Servidor de casa y rotación desde el índice** (OPT J1, J2; RYP `lan_*` «desaparecen»): `home.rs` no despierta al motor; portadas del caché; chunks de 64 KiB (J3). | S |
| I7 | **Arranque** (OPT K1–K4): settings + índice (< 20 ms) → ventana con la última vista desde el caché → tras el primer cuadro bandeja, atajos, SMTC, reproductor, LAN → a los 2 s escaneo → a los 30 s actualización, seguidos, herramientas; **`Engine::spawn` deja de correr al iniciar**; `--background` sin ventana ni renderer; nada de COM/monitores/DWM antes del primer cuadro; nada de red al arrancar (I4). | M |
| I8 | **Bandeja liviana**: soltar caché de imágenes y atlas al cerrar la ventana (OPT C7); abrir desde la bandeja < 300 ms (C8); planificador por tiempo (C6) y portapapeles por evento (C5). | S |
| I9 | ✅ (2026-11-09, C203) **Vigilar carpetas** con `notify` (debounce 2 s, ignorar `.part`, solo unidades fijas; OPT E3). Reemplaza la «relectura cada 4 s» de PAR §5.3 sin perder su efecto (lo bajado aparece solo, sin parpadear). | M |
| I10 | ✅ (2026-11-09, C204, R41) **Verificación con la app actual**: comandos `lib_*` en `src-tauri` detrás de `BAKIN_LIB=rust` (PLAN 0.19.1) **solo para correr el smoke completo de hoy (75 checks) sobre el índice nuevo**; no se instala ni se envía así; el flag se borra en β. | S |

**Compuerta α3**: smoke completo en verde con `BAKIN_LIB=rust` y con `BAKIN_LIB=python` (R41: un
solo escritor por archivo en los dos valores); arranque con 3500 < 1 s; «abrir desde la bandeja
→ biblioteca» sin motor y < 300 ms; `tray_music_mb ≤ 20`; C5, C13, C26 → «A (Rust)»; C117.

**Hecho, α3 (2026-11-09; QA C200–C204, R41):**

* **Primero los tests**: los 15 casos de `test_library.py` portados con los mismos fixtures a
  `desktop/core/tests/index.rs` (+ 7 nuevos: páginas de 60 y forma de la página, caché, cachés del
  motor leídas y nunca escritas, raíz lenta, vigilancia, arranque con 3500); después el código.
* **`bakin-core` (feature `index`, en `default`)**: `index.rs` (colecciones, escaneo en orden de
  `os.walk`, caché propia, cambios), `index/query.rs` (`library.query` exacto), `index/watch.rs`
  (I9), `imageinfo.rs` (I3), `trash.rs` (I4). API para I6–I8: `Index::open_cached` (dibujar ya
  desde la caché), `current()` (sin reescanear), `query()` (la lista entera, sin páginas),
  `music_counts()`, `watch_roots()`, `watch::start`, `start_colors`.
* **Paridad** (`tests/test_index_parity.py`, motor y `bakin-core-probe lib` sobre las mismas
  carpetas): 21 filtros × páginas de 60 idénticos (ids, claves, orden, miniatura con la misma
  clave), resumen y `library-folders.json` byte a byte, meta escrito por uno y leído por el otro
  (bytes iguales), borrar en uno y restaurar en el otro con el mismo `BAKIN_FAKE_BIN`.
* **D5 (técnica, se informa)**: **sin SQLite**. Caché JSON (`BakinData/cache/library-index.json`,
  solo la escribe el shell), medida en release con 3504 archivos: leer la caché 16–20 ms; + escaneo
  incremental (recorrer y `stat` de todo, sin leer ninguno) ≈ 110 ms; + primera página con 60
  miniaturas nuevas ≈ 145 ms. `bincode` tampoco hace falta.
* **I10**: `src-tauri` feature `rust-lib` (solo la copia del smoke; `release.ps1` no la usa),
  `src/libindex.rs` con los 14 `lib_*`; `call()` de la página y `engine_call` los usan solo con
  `BAKIN_LIB=rust`. Las vistas de Música (`filters.music`) siguen en el motor hasta α4; después de
  cada cambio el motor, si corre, relee (`library_reload`). **Smoke completo verde en los dos
  modos** (78/78 con `BAKIN_LIB=rust`, 77/77 + «papelera de prueba» con el motor; el smoke usa
  `BAKIN_FAKE_BIN` siempre); arranque 300 fotos 233 ms (motor 652), 3800 fotos 197 ms (motor 660).
  Falta de la compuerta: «abrir desde la bandeja < 300 ms» y `tray_music_mb` con el índice (I7/I8).
* **R41**: con `BAKIN_LIB=rust` el escaneo del motor no escribe el meta; `library_redownload` con
  `keep_meta`; los trabajos del motor que aún escriben meta (Wallhaven hasta α7, «Mejorar copias»,
  importar respaldo) quedan como excepción anotada en QA R41.

---

### 5.5 1.0-α4 «Música» — 🟡 (U1 ✅, U5–U12 ✅ nativos; falta la compuerta con la música del usuario, D6; 2026-11-11)

La pantalla más grande. Se hace sobre el núcleo de Música en Rust (RYP §8 paso 3), y se
construye **con la lista de PAR como checklist** (§6 de este archivo).

| # | Ítem | Tamaño |
|---|---|---|
| U1 | ✅ (2026-11-09, C210–C214; ver «Hecho, U1/U11» abajo; la pantalla nativa lo usa y escribe las reproducciones y saltos ella misma desde 2026-11-11, C254) **Núcleo de Música en Rust** (`core/music/`), portando **los tests antes que el código** (RYP §10 «Tests»): reproducciones/saltos/estado (`plays.json`, `plays-log.jsonl`, `skips.json`; los `*-pending.jsonl` se suman por última vez), vistas (`top/recent/never/artist/album/playlist/mix/queue/rules/added/radio`, `music_groups`, `music_overview`), playlists normales e inteligentes (reglas, `sort_items`, m3u8), mixes y radio (`StdRng` con hash de la fecha: los mixes del día de la migración cambian una vez, aceptado), estadísticas, duplicados (`unicode-normalization`), limpiar títulos (`regex`), escritura de tags + portada + `tags-backup.jsonl` + deshacer (`lofty`), espejo (plan/apply, manifiesto, hard link, Papelera). MusicBrainz y LRCLIB **siguen en el motor** hasta α7 (el shell lo despierta solo para «Buscar en MusicBrainz»/«Buscar en LRCLIB»). | XL → U1a plays+vistas, U1b playlists+mixes+stats, U1c dupes+tagclean+tagfix, U1d espejo |
| U2 | **Marco de la ventana principal y barra superior** (PAR §1, §2): 1280×840, mínimo 520×560, borde `DWMWA_BORDER_COLOR`, controles de ventana, bordes de resize, arranque frío sin «desarmado» (`show: false`); marca y ☰ (Ctrl B), pestañas `Música`/`Imágenes` + «+» con «Descargas»/«Convertir» (`menuitemcheckbox`, `ui-state.tabs`), búsqueda `Ctrl K`/`Ctrl F` con debounce 250 ms y «pegar un enlace abre el hub», anillo de progreso, «Descargar» (Ctrl D), ⚙, pastilla de actualización; responsive de PAR §27.9 (1100/1000/960/900/760/640/560, mínimo 520). **✅ 2026-11-09** (`gui/src/main_window/` mod, chrome, topbar; datos por `trait Library`/`Status` con fakes; estado en `ui-state.json` vía `Prefs`; maximizada vuelve **sin activar**: `WS_MAXIMIZE` + área de trabajo, nunca `SW_MAXIMIZE`; fuera de una copia de prueba el archivo solo se lee hasta β). Igual a la web: `compare.ps1 -Frame` → `gui/reference/compare/frame-{1280,980,720}.png`, 2,0 / 2,4 / 0,9 % de píxeles distintos (texto e interletrado, como las piezas). QA C220, C221, C224; smoke nativo C31–C34, C74, C76, C78, C105 del marco. Falta: anillo y pastilla con datos reales (α6/β); detrás de «Descargar», ⚙, la versión y «+» de Playlists hoy hay un diálogo «llega en una etapa próxima». | L |
| U3 | **Fondo de la ventana** (PAR §3): procedural estático (4 luces, grano determinista), redibujado solo por tamaño (350 ms) o portada con «Con el color de la portada»; fundido 0,8 s; **y su versión pre-desenfocada** para el frost (OPT B1). **✅ 2026-11-09** (`backdrop.rs`: `Backdrop::with_settle(350)`, `cover_tint`/`hues_for` = `coverTint`/`backdropHues`, fundido con el frost que cambia a mitad; `MainWindow::set_cover_tint` espera la portada del reproductor, U8). QA C223. | M |
| U4 | **Barra lateral** (PAR §4): plegada a íconos de 58 px / cajón ≤ 900 px; tarjeta Música con las 11 vistas y contadores, Mixes, Playlists con «+»; Carpetas con «+» y ✕ (diálogo «¿Quitar esta carpeta de la biblioteca?»); el contador de la lista solo cuando la lateral no lo muestra (§4.1). **✅ 2026-11-09** (`main_window/side.rs` sobre la pieza `Sidebar`, que suma la ✕ de carpeta, los íconos de mix/playlist y `title`; cajón que cierra con un clic afuera, Esc o al cruzar 900 px; Tags plegada = un botón). Con `BAKIN_LIB=rust` los números, carpetas, tags, mixes y playlists salen del índice y del núcleo de Música en Rust (`app/src/library.rs`: `index::overview` + `music::views::Music::overview`); sin él, `FakeLibrary` (la comparación y el smoke necesitan números fijos). Los textos pasan por `bakin_core::i18n` (`tr`/`tn`, la tabla de la web). QA C222. Falta el `max-height: 40vh` con scroll propio de las listas de carpetas (hoy scrollea la columna). | M |
| U5 | ✅ (2026-11-09, C240; ver «Hecho, U5–U10/U12» abajo) **Lista de temas** (PAR §5, §7.2): `list()` virtual, encabezado con tick «Seleccionar todo» y columnas ordenables en dos sentidos (▲/▼), fila con tick al hover + ♥ + portada + título/artista/álbum/Agregada/duración/formato (`low`/`low-go`/`lossless`), `.playing`, vista compacta, responsive de columnas; estados vacíos **con sus textos exactos** (PAR §5.4) y acciones; búsqueda sin resultado → «Buscar «q» para bajar». | L |
| U6 | ✅ (2026-11-09, C242) **Vistas agrupadas y especiales** (PAR §7.1): Artistas/Álbumes (tarjetas, `back`), Estadísticas (chips de período, tiles, listas, 24 barras, texto «Cuenta desde el…»), Cola (desde el que suena, ✕/Supr, **arrastrar para reordenar**, «Vaciar lo que sigue»), Radio, playlist con sus botones. | L |
| U7 | ✅ (2026-11-09, C241) **Acciones y menús** (PAR §7.3, §7.4, §8): «▶ Reproducir», «Aleatorio ⌄» con los 4 tipos, «Baja calidad», ⋯ (Vista compacta, Limpiar, Duplicados); menú contextual del tema (mismas etiquetas que la barra de selección: PAR §0 «Un nombre por cosa»); barra de selección que reemplaza los filtros, Ctrl A / Supr / Esc, «Seleccionar las {n} cargadas». Menús anclados a un punto de 1 px en el puntero (`anchored` + `deferred`). | M |
| U8 | ✅ (2026-11-09, C244; dos filas ≤ 900 px y `syncKeepAlive` 2026-11-11, C253/C254: sin bandeja todavía, cerrar sonando minimiza) **Barra del reproductor** (PAR §9, §9.1): tres zonas (dos filas ≤ 900), locate (C29), ⤨ con clic derecho (4 tipos, ✦/◉/●), ⏮/⏭ clic = ±N s / clic derecho = tema, ▶/⏸, 🔁 off/all/one, seek con hover-time y **A–B por clic derecho** (etiqueta «Repetir un tramo»), badge del temporizador, ♥, «Letra», «Cola (Q)», «Temporizador» (diálogo con chips), «Modo mínimo (N)», «Silenciar (M)», volumen; toasts de `notice`/`error` del player con los textos de hoy; `syncKeepAlive`. Atajos de PAR §21 (Espacio, Ctrl ←/→, ←/→, F, M, S, R, Q, L, N). | L |
| U9 | ✅ (2026-11-09, C244; «Buscar en LRCLIB» vía motor) **Panel de letra** (PAR §10): a la derecha, la lista le hace lugar; línea actual centrada; clic = seek; vacíos con sus textos; «Buscar en LRCLIB» y la pregunta de una sola vez «¿Buscar la letra sola cada vez…?» → «Buscar siempre». | M |
| U10 | ✅ (2026-11-09, C243; carpeta espejo 2026-11-11, C252; MusicBrainz vía motor; «Mejorar calidad» y «Volver a bajar» deshabilitados con su motivo hasta que este binario tenga la cola) **Diálogos de Música** (PAR §7.6, §7.7, §5.6): playlist (normal/inteligente con reglas y vista previa en vivo 350 ms), «Agregar a playlist», etiquetar, «¿Eliminar?» (Papelera + «Deshacer» 8 s), «Limpiar títulos y artistas» (con MusicBrainz vía motor), «Duplicados», «Mejorar calidad» (encola vía motor hasta α5), carpeta espejo (menú «Espejo ✓», `ask` de adopción y de «¿Sacar un tema…?»), exportar `.m3u8` (diálogo nativo de GPUI). Todos con el borde superior a la misma altura; Esc cierra; toasts por encima (PAR §0 «Diálogos», «Toasts»). | L |
| U11 | ✅ (2026-11-09, C215) **i18n en Rust**: `core/i18n` con español como clave y la tabla de `ui/i18n/en.js` portada; `tr`/`tn` con `{vars}`; «Automático» sigue a Windows; cambiar idioma redibuja (ya no «recarga la página»); bandeja incluida. Textos **idénticos** a los de hoy (los chequea el smoke). | M |
| U12 | ✅ (2026-11-09/11, C240–C246, C250–C254: capa 1 `gui/tests/music.rs` + `music_more.rs`; C90, C103 y `scroll_frame_p95_ms` nativos: scroll de 5214 temas con la rueda p95 4,3–4,6 ms por cuadro (render → fin del pintado; antes de cachear los números de la muestra, 16,1), Música igual a la web 7,3 / 8,2 / 8,4 %) **Pruebas de Música**: capa 1 con `iterations` para C38/C69 (lista virtual, carreras), C6/C7/C35/C54/C112 como estado y acciones (TEST §3.1); los checks de Música (C6–C8, C35, C38, C59, C69, C73, C81, C82, C90, C109, C110, C112, C94, «vistas de música», «reproductor») pasan al cliente `native` con su número; C105 (anchos) y C103 (accesibilidad: reglas sobre `/tree`, Tab, un modal, Esc) nativos para esta pantalla; `scroll_frame_p95_ms` en `/metrics`. | L |

**Compuerta α4**: `test_music_views.py`, `test_mixes.py`, `test_dupes.py`, `test_tagclean.py`,
`test_tagfix.py`, `test_mirror.py` portados y en verde (contados en HANDOFF: los que se van de
Python y los que llegan a Rust); `plays.json` escrito por Rust lo lee Python sin cambios; ventana
Música abierta **≤ 100 MB y visible < 1 s** con los 5200 temas del usuario; C118; **D6: el usuario
usa la pantalla Música una semana con su música real sin volver a la vieja** (con el binario nuevo
como su Bakin de esa semana, respaldo previo del `BakinData`, el viejo cerrado).

**Hecho, U1/U11 (2026-11-09):**

* **U1 ✅ (núcleo)**: `bakin-core::music` (feature `music`, en `default`): `store` (plays, saltos,
  log, `player.json`; los `*-pending.jsonl` se suman una última vez al abrir y se borran;
  `record_skip` escribe `skips.json` directo), `views` (`Music`: las 13 vistas, `overview`,
  `groups`, `stats`, `dupes`/`dupes_resolve`, `export_playlist`, espejo `mirror_set/allow/run/off`),
  `playlists` (reglas, `sort_items`, `apply_rules`, `playlists.json` conservando campos y orden,
  `.m3u8`), `mixes` (mixes + radio), `dupes`, `tagclean`, `tagfix` (respaldo + deshacer sobre un
  `trait Tagger`) + `tagwrite` (lofty: ID3v2.4 con el ID3v1 que haya al día, Vorbis/FLAC,
  MP4), `mirror`, `loudness` (solo `load`/`energy`). El índice entra por `trait Library` (hoy un
  `Vec<Song>`; el `core::index` de α3 lo implementa). Mismos archivos, **mismos bytes**: fixtures
  de Python en `tests/fixtures/music` (`make_music_fixtures.py`) + `cargo test --test music_parity`
  + `tests/test_music_parity.py` con `bakin-music-probe` en los dos sentidos (un lote de tags de
  Python lo deshace Rust y al revés; una carpeta espejo de uno es «nada que hacer» para el otro).
  **Diferencias aceptadas** (QA C212/C213): el generador de los mixes/radio/«aleatorio» es propio
  (xoshiro256** con SHA-1 de «día + nombre», no Mersenne Twister: el día del cambio los mixes
  cambian una vez); `casefold` sin Cherokee/«և»/ypogegrammeni, `\b` junto a marcas combinantes;
  el bitrate calculado de un Ogg reescrito puede moverse ≤ 2 kbps. Siguen en el motor:
  MusicBrainz, LRCLIB, el escaneo de loudness y `music_tracks` (las ganancias).
  **Tests portados** (antes que el código): de la compuerta, 126 de 130 (`test_music_views` 8/12
  —quedan los de `lan_*` y fotos/música del índice—, `test_mixes` 6, `test_dupes` 18,
  `test_tagclean` 74, `test_tagfix` 6, `test_mirror` 14) + 6 de `test_player`, `test_service` y
  `test_library_clean`; **92 tests Rust nuevos** (83 en `music::*`, 5 en `i18n`, 4 en
  `tests/music_parity.rs`) y 12 pytest de paridad. Los de Python **no se van todavía**: el motor
  sigue siendo el dueño de estos archivos hasta que la pantalla nativa los use (RYP §7, un
  escritor por archivo).
* **U11 ✅**: `bakin-core::i18n`: `tr`/`tr_vars`/`tn` con `{vars}` como i18n.js, `resolve`
  («Automático» = idioma de Windows; sin elegir = español), `set_lang` + `generation()` para
  redibujar. La tabla `core/src/i18n_en.rs` se **genera** de `ui/i18n/en.js` con
  `tools/geni18n` (Go; `-check` en `bakincheck` y un cargo test que falla si quedó atrás). Los
  textos de la bandeja pasaron a `en.js` y el shell de Tauri lee la misma tabla.

**Hecho, U5–U10/U12 (2026-11-09):**

* **La pantalla** (`gui/src/main_window/`): `music.rs` (estado y acciones), `music_view.rs`
  (tarjeta, lista, tarjetas agrupadas, estadísticas, cola, menús, barra del reproductor, letra,
  toasts con acción), `music_dialogs.rs` (los diálogos), `music_data.rs` (`MusicTrack`,
  `MusicQuery`, `Stats` y la biblioteca de muestra), `player.rs` (`trait Playback`, `SamplePlayback`).
  La lista entera en memoria, dibujada con `gpui::list` (encabezado = ítem 0, scrollea con la
  lista); **GPUI olvida las alturas sugeridas cuando cambia el ancho de la lista**: sin volver a
  darlas (`rehint_list`), un flick se frenaba donde terminaban las filas medidas (el C69 de la web,
  otra vez); hallado por la prueba de capa 1. Todas las acciones van por
  `Library::music_call(método, params)` con los nombres del motor.
* **Datos reales** (`BAKIN_LIB=rust`): `app/src/library.rs` implementa la lista, grupos,
  estadísticas, favoritas/tags/borrar/restaurar (índice), playlists (núcleo), duplicados,
  limpiar títulos (`tagfix` + lofty, con su respaldo y «Deshacer»), exportar `.m3u8`;
  `app/src/playback.rs` es `bakin_media::Player` (estado de `Live` + último `state`; `notice`/
  `error` → toasts; reproducciones y saltos a los `*-pending.jsonl` como el mini). Portadas por
  `app/src/covers.rs` (compartido con el mini). Sin `BAKIN_LIB` corren la biblioteca de muestra
  (5214 temas generados; `BAKIN_SAMPLE_SONGS=n`) y el reproductor de muestra. Van al motor (que
  este binario aún no abre: «El motor no está disponible.»): «Mejorar calidad», MusicBrainz,
  «Buscar en LRCLIB».
* **Pruebas**: capa 1 `gui/tests/music.rs` (15; C38 con 12 iteraciones, C69 con 8) + 7 unitarias;
  smoke `-Native` con 14 checks nuevos de Música (C6, C24/«reproductor», C35, C38, C59, C69,
  C73/C109, C81, C82/C112, C94, C110, «vistas de música»/C8, diálogos, sin errores): verdes.
  QA C240–C246.
* **Igual a la web**: `compare.ps1 -Music` (página generada por `bakin-compare music-page`: la del
  marco con la tarjeta de `index.html` y las mismas canciones de muestra) →
  `gui/reference/compare/music-{1280,980,720}.png`: **7,3 / 8,6 / 9,0 %** de píxeles distintos (2026-11-11: **7,3 / 8,2 / 8,4 %**, con ↻ en la página y los chips `gm-chip-plain` sin relleno: «Baja calidad», ☑, ↻, los de playlist y Cola; lo que queda es texto e interletrado y una deriva de &lt;1 px por fila)
  (las filas a 1 px, el texto). `-Frame` usa la misma página (la tarjeta del marco ahora es la lista);
  los números de la lateral de `bakin-frame.html` son los de la muestra.
* **Compuerta medida** (perfil `smoke`, 5200 temas generados por `tools/genmusic`, en una copia de
  prueba con su propio `out_dir`): índice real **338–347 ms y 65–69 MB** (la primera apertura,
  que arma la caché del índice leyendo los 5200 archivos, 3,9 s); muestra **173–193 ms y 50 MB**.
  Falta medirla con los 5200 temas del usuario (D6).
* **Hecho 2026-11-11** (`gui/src/main_window/music_more.rs`, QA C250–C254): las reproducciones y
  saltos del reproductor nativo los escribe `core::music` (`Counts` compartido con `CoreLibrary`:
  `plays.json`, `plays-log.jsonl`, `skips.json`; los `*-pending.jsonl` viejos se suman una vez; el
  mini `--mini`, que convive con el motor, sigue con los pending); la nota cuando la portada de un
  tema no carga (`with_fallback` en `Cover`, la fila y la barra); ↻ «Volver a leer la biblioteca»;
  «Eliminadas» de Música (restaurar, «Quitar de la lista»; «Volver a bajar» y «Mejorar calidad»
  deshabilitados con «El motor no está disponible.» mientras este binario no tenga la cola:
  `Library::queues`); carpeta espejo (chip, menú, `ask` de adopción y de «Sacarlos», sincronización
  en un hilo propio con sondeo mientras corre; `BAKIN_FAKE_PICK` en copias de prueba en vez del
  diálogo de Windows); barra del reproductor en dos filas ≤ 900 px; `syncKeepAlive` (sonando y
  `bakin.background` ≠ «off»: cerrar minimiza sin activar); la sonda mide el trabajo de cada cuadro
  (`/metrics.frame_ms`, `?reset`). Smoke nativo con C90, C103, `scroll_frame_p95_ms` y C250–C254.
* **«Invalid window handle» (mini, intermitente)**: no se reprodujo en 3 corridas del smoke nativo
  (2026-11-11). El texto es el `HRESULT` 0x80070578 de Windows; lo único que lo puede loguear como
  error es `gpui-pre-windows` al soltar una ventana (`WindowsWindow::drop`: `ShowWindowAsync(…).log_err()`
  y, en una tarea aparte, `RevokeDragDrop`/`DestroyWindow(…).log_err()`) cuando el HWND ya no existe:
  una carrera de GPUI entre ese cierre diferido y la salida (`/quit` → `cx.quit()`) o el ⤢ del mini
  (`remove_window` + abrir la ventana completa). No es código de Bakin (Bakin no loguea errores de
  Win32); si vuelve, el texto del problema trae el `target` que lo confirma. No se filtra.
  **Corregido (2026-11-13, C510):** volvió y la sonda dijo dónde: el redibujado de GPUI (su hilo de
  VSync, `platform.rs:502`), no el cierre de la ventana ni el cursor; se deja afuera solo ese registro.
* Smoke nativo: el C182 de la galería (`toggle-off` sin anillo) y la rueda del mini (C77/C36) fallaron
  una vez cada uno y pasaron en las corridas siguientes; en otra corrida completa la ventana de piezas
  dejó de responder a la sonda en `/ring?id=eq-band7` (504) y pasó 2/2 sola: intermitentes, fuera de lo que
  tocó esta tanda (la PC estaba con un stream). Los checks de Música pasaron en las 4 corridas.
* **Falta**: D6 (una semana con la música del usuario) y medir la compuerta con sus 5200 temas;
  sincronizar los espejos al abrir (Python lo hace con `mirror_all_soon`); la bandeja (β).

---

### 5.6 1.0-α5 «Cola, programador y modo juego» (= 0.19.2) — 🟡 (Q1 ✅, Q2 ✅, Q3 ✅, Q5 ✅, Q6 ✅ detrás de `BAKIN_QUEUE=rust`; Q4 🟡 en el shell Tauri; 2026-11-09)

| # | Ítem | Tamaño |
|---|---|---|
| Q1 | ✅ (2026-11-09, C230; ver «Hecho, α5» abajo; «Mejorar copias» y `move_plays` siguen en el motor, que los corre dentro de `run_media`) **`core/queue.rs`**: `queue.json` **mismo formato** (`items` serializados como `service._serialize` + `holds` por carril, `QUEUE_LIMIT 2000`); worker en el shell; carriles (Wallhaven y conversiones por delante de la música, PAR §13); `requeue`, `stopped`, `paused`; `library_upgrade_audio`/`_finish_upgrade`/`move_plays` (RYP «Mejorar copias»). El motor pasa a **stateless**: `run_media(item)`, `run_expand`, `run_wallhaven`, `run_convert`, `analyze`, `list_entries` reciben el ítem, emiten progreso, devuelven `outcome` + `stats`. Flag `BAKIN_QUEUE` una versión, **un dueño** del `queue.json` (RYP §7). | XL → Q1a persistencia e ida y vuelta, Q1b worker y carriles, Q1c motor stateless |
| Q2 | ✅ (2026-11-09, C233) **Programador en Rust** (`core/scheduler.rs` sobre el reloj de `scheduler.rs`): horarios, límite diario (`media.json`), pausas 429 (YouTube 6 h, Wallhaven 1 h), «mañana 00:05», seguidos (`follows.json`, historial de 30), revisión diaria de yt-dlp (nunca al arrancar ni en modo juego: OPT F8, I4; **✅ ya en el motor Python, 2026-11-07, C134**: 5 min de gracia desde que arrancó Bakin y nada en juego; portarlo así), medianoche cruzada y pushback de `test_background.py`; `sleep_if_idle`/`resume_due` desaparecen. | L |
| Q3 | ✅ (2026-11-09, C232; con `BAKIN_QUEUE=rust`; «Catálogo: dormido» en Consumo llega con la ventana nativa, cuando el motor sea solo el catálogo) **Ciclo de vida del motor**: `engine.rs` arranca por trabajo y cierra al minuto sin pedidos **aunque la ventana esté abierta** (RYP §9); `Consumo` muestra «Catálogo: dormido»; `engine-exit` ya no borra la cola (PAR §28.29). | S |
| Q4 | **Modo juego** (`core/gamemode.rs`; OPT C1, F3, F4, B3, A6, D3): `SetWinEventHook(EVENT_SYSTEM_FOREGROUND, WINEVENT_OUTOFCONTEXT)` + `SHQueryUserNotificationState` (sin inyección ni sondeo de procesos: OPT X19); mientras dura: preajuste **Sobrio**, sin animaciones, mini a 1 Hz y opaco si Z3 lo pidió, motor/yt-dlp/ffmpeg a `BELOW_NORMAL` + `PROCESS_MODE_BACKGROUND_BEGIN`, **Job Object** con `KILL_ON_JOB_CLOSE` y tope de CPU, captura del escritorio apagada, sin chequeos de actualización ni seguidos, buffer de audio 2–3 s, **el audio nunca baja de prioridad** (OPT X5); visible como ícono en bandeja/mini; **D7**: «Límite de velocidad en modo juego» (opción, apagada). **🟡 adelantado en el shell Tauri, 2026-11-07** (C120, C133, C134): `src-tauri/src/gamemode.rs` (hook de foreground fuera de contexto + `SHQueryUserNotificationState`, mira al cambiar y cada 5 s como mucho, sale tras 10 s sin juego; máquina de estados con test), `job.rs` (motor en Job con `KILL_ON_JOB_CLOSE` y *silent breakaway*; motor a `BELOW_NORMAL` en juego), `bakin/tools.py::Job` (yt-dlp/ffmpeg en el Job propio del motor, arrancados suspendidos; `BELOW_NORMAL` en juego; el motor en `PROCESS_MODE_BACKGROUND_BEGIN`), sin chequeos de actualización/seguidos/yt-dlp ni despertar el motor en juego, evento `gamemode` y `{"cmd":"set","game_mode":…}` al reproductor (el buffer lo pone A9). **Falta** (con la interfaz nativa): Sobrio, sin animaciones, mini a 1 Hz y opaco, captura apagada, ícono, tope de CPU del Job, D7; mover `gamemode.rs` a `core/`. | L |
| Q5 | ✅ (2026-11-09, C231) **«Mandar a Bakin» y `bakin://` sobre la cola nueva**: `home.rs::bakinLink` encola en Rust; el aviso «El teléfono mandó un enlace» (previa P4) se emite desde el shell. | S |
| Q6 | ✅ (2026-11-09, C12 → A, C230) **Pruebas**: `test_background.py` portado a `cargo test core::scheduler::*` (persistencia, tic, límite, medianoche, pushback 6 h; R19/R20/R23 a Rust); smoke C12 → **A** con `BAKIN_FAKE_ENGINE=1` (un `run_media` que «baja» un WAV generado en 2 s); una cola guardada por Python la retoma Rust y al revés (fixture). | M |

**Compuerta α5**: todo lo anterior en verde; `tray_downloads_mb ≤ 100` entre trabajos (solo el
shell: RYP §5); C119; C120 (modo juego); **PresentMon con el juego y una descarga corriendo**
(protocolo Z3, lo corre el usuario cuando juegue).

**Hecho, α5 (2026-11-09; QA C230–C233, C12 → A, R41 parte α5):**

* **Primero los tests**: `tests/test_background.py` portado a `desktop/core/tests/queue.rs` (los 11 casos
  de la cola: persistencia, el trabajo en curso primero al cerrar, pausa con hora que se levanta sola,
  límite diario hasta mañana 00:05, presupuesto y `requeue`, freno de YouTube 6 h con el enlace primero,
  «Me gusta» leída una vez, aviso a la ventana, historial de 30, ✕ que deja la cola) + 17 nuevos
  (carriles y orden, límites y duplicados, quitar/cancelar, `stopped`, el motor que muere, conversiones
  con archivos que ya no están, `queue.json` byte a byte, horario cruzando medianoche, `media.json`,
  reglas de yt-dlp, `tools/state.json`, seguidos y `follows.json`); después el código.
* **`bakin-core` (feature `queue`, en `default`)**: `queue.rs` (ítems con la forma de `_serialize`,
  carriles, holds, límites, `add`/`start_next`/`finish`/`shutdown`, `state` = `_queue_state`) y
  `scheduler.rs` (horario, límite, freno por carril, `gate` antes de cada trabajo, `YtdlpCheck`,
  seguidos); `pyjson::to_string_compact` (`separators=(",", ":")`). Sin hilos ni reloj: la hora la pone
  quien llama (los tests, cualquiera; el shell, la local).
* **Cruce Python ↔ Rust**: `tests/fixtures/core/queue/queue-python.json` lo escribe `bakin.service`
  (`test_queue_fixture_is_what_python_writes`; `BAKIN_UPDATE_FIXTURES=1` lo regenera); Rust lo carga y lo
  guarda igual (cargo test), Python carga el de Rust y lo guarda igual (pytest), y una ida y vuelta en
  vivo con `bakin-core-probe queue`.
* **Motor stateless**: `run_media`/`run_expand`/`run_wallhaven`/`run_convert` reciben el ítem como lo
  guarda `queue.json`, emiten los mismos eventos y devuelven `outcome` + `blocked`/`limit_reached`/
  `history`/`count`/`skipped`/`dir` (o `ids` + `child_preset`, u `outputs`); además `job_cancel`,
  `queue_take`, `follow_prepare`, `wallhaven_follow_prepare` (solo para el shell, nunca la página). Con
  `BAKIN_QUEUE=rust` el motor no restaura ni guarda la cola, no corre su programador ni escribe
  `follows.json`; sin él, todo como antes (cada `_run_*` de Python = `_*_job` + sus consecuencias en la
  cola). `BAKIN_FAKE_ENGINE=1` (solo con `BAKIN_HOME`): un `run_media` que «baja» un WAV en 2 s.
* **Shell** (`src-tauri` feature `rust-queue`, solo la copia del smoke; `src/queue.rs`): el worker
  (gate de horario/límite → `run_*` en el motor → `finish`), el programador cada 15 s (levanta holds,
  seguidos cada 5 min, yt-dlp diario, nada nuevo en juego) y `Engine::call` como única puerta: los
  métodos de la cola se contestan en Rust y los que encolan corren en el motor y sus trabajos entran por
  `queue_take` (página, bandeja, teléfono, `bakin://` confirmado, actualizador: un solo camino). Q3: con
  el flag el motor no arranca con Bakin y se va al minuto sin pedidos aunque la ventana esté abierta (un
  pedido en vuelo cuenta: `quiet_for` = 0); si muere a mitad de un trabajo, el trabajo vuelve primero con
  su carril en espera. Q4 (`gamemode.rs`) no hizo falta moverlo a `core/`: el programador solo pregunta
  `gamemode::on()`.
* **Compuerta**: smoke completo verde con `BAKIN_QUEUE=rust` y sin él (C12 con el motor falso en los dos,
  C231 el enlace del teléfono, C106, C43 en la bandeja: entre trabajos solo el shell). Falta de la
  compuerta: `tray_downloads_mb` (se mide con la ventana nativa), C120 completo y PresentMon (Q4, con la
  interfaz nativa). El flag se borra en β junto con `BAKIN_LIB`.

---

### 5.7 1.0-α6 «Descargas, Convertir y el hub» — 🟡 (D1 ✅, D2 🟡, D3 ✅, D4 🟡, D5 🟡, D6 ✅, D7 🟡, D8 🟡; la cola nativa ✅; 2026-11-11)

| # | Ítem | Tamaño |
|---|---|---|
| D1 | **`core/mediadl.rs`** (RYP §4 «yt-dlp, integración», §5): `build_args`, `cookie_args`, `Runner` leyendo `[bakin-p]/[bakin-s]/[bakin-d]`, `friendly_error` con los regexes y **los textos idénticos** (`AUTH/BLOCKED/DISK_FULL/OFFLINE/GONE/COOKIE_DB`), `analyze -J`, `list_ids/list_entries`, `archive.txt`, `scan_existing` con ffprobe, `leftover_videos`; **Job Object** en vez de `taskkill /T` (el árbol muere con Bakin); presets (`media.json` v1, `clean_preset` **sin `..` ni separadores en `template`**, `folder` relativo para importados: SEC §5, §12.5), `classify_media`/`suggest_preset`; varios enlaces sueltos del mismo preset en un solo proceso (OPT F2); `--concurrent-fragments 3` solo video (F5); `PYINSTALLER_RESET_ENVIRONMENT` ya no hace falta. | XL → D1a argumentos + presets, D1b Runner + errores + Job Object, D1c analyze/listas/archive |
| D2 | **Vault DPAPI y Credential Manager en Rust** (`CryptProtectData`, `CredReadW`; mismo blob y target: RYP «Vault», «Credential Manager»): `scratch`/`wipe` con ceros/`sweep` al arrancar, `_vault_leave` (cookies renovadas vuelven si siguen con sesión), `cookies_*` y `cookies-health.json`. **Herramientas** (`tools.rs`): releases oficiales, SHA-256 del mismo release, staging + rename, **tope de 500 MB por miembro al extraer** (SEC §5), `.old`, «desde PATH» visible. | L |
| D3 | **Convertir** (`core/convert.rs`): ffmpeg con `-progress`; imágenes con `image` (WebP con calidad vía ffmpeg: RYP «Convertir»); «Conservar metadatos». **Loudness**: ffmpeg `ebur128` portado; medir el crate `ebur128` en proceso y elegir por CPU (OPT D7). **Mover descargas / deshacer** (`relocate.rs`, SHA-256 entre discos) y **mover la carpeta de datos** (`redirect.txt`). | L |
| D4 | **Pantalla Descargas** (PAR §13): lateral con resumen y «Configurar descargas…»; cabecera «Hoy: {today} de {limit}», «Pausar»/«Reanudar» (oculto sin nada), «Limpiar las listas»; banner `role=status` con el motivo y «Siguen {hoy\|mañana\|jueves} a las {hh:mm}»; «Bajando ahora» con las fases textuales; «Siguiente (n)»; «Con problemas (n)» (no se van solas; «Reintentar» no tras 429/bot); «Listas · hoy (n)» + «Abrir carpeta»; vacío; Seguidos (cada 5 min, «Revisar todos ahora», historial); «Ver el registro» (400 líneas, `aria-live`); avisos de Windows (desde el shell siempre, ya sin página). | L |
| D5 | **El hub «Descargar»** (PAR §12): nav «Buscar música» (catálogo vía `bakin-catalog`, miniaturas en lote **bajadas por el shell con caché en disco** ≤ 4 en paralelo: OPT I2), «Fondos de Wallhaven» (vía motor hasta α7), «Un enlace» (`LINK_MODES`, recientes, `actionsFor` por tipo incluidos «Me gusta» y varios enlaces); diálogo «Descargar música o video» (analiza, «Detectado», preset por sitio, playlist con rangos, tramo, capítulos, subtítulos, formato/calidad/resolución, resumen); «Seguir»; «Desde Spotify» (+ CSV por diálogo nativo); «Mejorar calidad»; presets (`#preset-dialog` completo, importar del script, «Registrar lo que ya tengo»); Herramientas; «Videos que quedaron en MP4». | XL → D5a hub + Un enlace + media dialog, D5b catálogo + Spotify, D5c presets + herramientas + seguir |
| D6 | **Convertir** (PAR §14): lateral con chips Imagen/Audio/Video y formatos con sus pistas; lista con progreso; **drag & drop desde el Explorador** (`IDropTarget` de GPUI con `CF_HDROP`; GPUI «Drag & drop»); «Convertir…» desde la selección. | M |
| D7 | **Enlaces desde afuera** (PAR §24): `bakin://` por `HKCU\Software\Classes\bakin` + `argv` de la segunda instancia (instancia única: mutex + named pipe, patrón de Zed); portapapeles por `AddClipboardFormatListener` (OPT C5; opt-in, un solo enlace ≤ 2048, texto del interruptor «Bakin mira lo que copias solo para ver si es un enlace; no guarda nada»: SEC §2); extensión (diálogo §24.3); **nada se encola sin confirmar** (PAR §28.36). Enlaces arrastrados desde el navegador: `IDropTarget` propio con `CF_UNICODETEXT` o se deja «pegar» (decisión técnica, barata). | M |
| D8 | **Pruebas**: `test_mediadl.py`, `test_cookies.py`, `test_vault.py`, `test_convert.py`, `test_loudness.py`, `test_relocate.py` portados; **test de nombres de archivo hostiles con yt-dlp real** (`..`, `..\..\x`, `CON`, `a:b`; SEC §5); una descarga real en la copia (`BAKIN_HOME`, nunca la cuenta del usuario) termina, se cancela y mata el árbol; «YouTube frenó» pausa 6 h y fuerza la revisión de yt-dlp; `usage` muestra yt-dlp y ffmpeg como hijos; checks de Descargas/Convertir/hub (C4, C12, C14, C33, C40, C42, C54, C64, C90–C93, C97, C106, C108, C111, C113) al cliente `native`; C121. | L |

**Compuerta α6**: lo anterior en verde; el motor **no tiene** `_run_media`/`_run_convert`;
`cookies` nunca en logs ni en `/state` de la sonda (grep del smoke).

**Hecho, α6 (2026-11-11; QA C260–C266):**

* **Primero los tests** (portados antes que el código, en `desktop/core/tests/`): `mediadl.rs` (los 29
  de `test_mediadl.py` menos dos: el de PyInstaller se invierte —el padre de yt-dlp ya es Bakin— y el de
  `is_low_quality` vive en el índice; + 5 nuevos), `cookies.rs` (los 7 de `test_cookies.py` y los 7 de
  servicio de `test_vault.py`), los 2 del módulo vault, `convert.rs` (los 7 de `test_convert.py`, con el
  ffmpeg real cuando está: `BAKIN_TEST_FFMPEG` o el que Bakin instaló, de solo lectura como hace pytest),
  `loudness.rs` (los 13 de `test_loudness.py` del módulo; los 2 de mixes ya estaban en `music`),
  `relocate.rs` (los 4 del módulo + 1; los 5 de servicio —`set_out_dir`/`undo_move`— siguen en Python:
  `ui-settings.json` es del motor hasta α7), `downloads.rs` (6: un trabajo entero con el Runner y el Job
  object contra `bakin-fake-ytdlp`). `test_hostile_names.py` corre también con **los argumentos de Rust**
  (`tests/test_downloads_rust.py`, yt-dlp real como paquete, sin red), y la línea de comandos de Rust es
  **idéntica** a la de `mediadl.build_args` para cada preset (pytest). El vault, en los dos sentidos.
* **`bakin-core` (feature `downloads`)**: `mediadl/` (presets y `media.json` con `_v`; `clean_preset` sin
  `..` ni unidad en el template; `classify_media`/`suggest_preset`; `build_args` con la guarda de nombres
  hostiles; `Runner` de `[bakin-*]`; `friendly_error` con los textos exactos; reintentos; cookies solo
  cuando el sitio las pide; «not a bot» corta; `analyze -J`; `list_ids`/`list_entries`; `archive.txt`;
  «Registrar lo que ya tengo»; MP4 sobrantes), `mediadl::cookies` (copia en claro compartida y borrada con
  ceros, `cookies-health.json`, importar, extensión, «usar las guardadas», olvidar), `vault.rs` (DPAPI con
  la misma entropía; Credential Manager), `job.rs` (**Job object** por herramienta: arranca suspendida,
  entra al job y recién ahí corre; `TerminateJobObject` para el ✕; `KILL_ON_JOB_CLOSE`; bajo normal en modo
  juego para todos los jobs vivos), `tools.rs`, `redact.rs`, `convert.rs` (ffmpeg con `-progress`;
  imágenes con `image`, rotación EXIF aplicada, WebP/AVIF con calidad por ffmpeg), `music::loudness`
  (`parse`, `measure` bajo normal, `scan` guardando cada 10, ganancias de pista y álbum), `relocate.rs`
  (rename o copia verificada por SHA-256), `downloads.rs` (lo del servicio: el ítem de un enlace,
  `media_job`/`expand_job`/`convert_job` con los mismos eventos, `media_*`, el motor falso del smoke).
  `bakin-fake-ytdlp`: el reemplazo de yt-dlp para tests y la copia del smoke (solo con `BAKIN_HOME`).
* **La cola del binario nativo** (`app/src/downloads.rs`): `core::queue` + `core::scheduler` corren en
  `bakin` como en el shell con `BAKIN_QUEUE=rust`, y los trabajos corren en Rust (yt-dlp y ffmpeg en sus
  Job objects); el motor Python solo para Wallhaven (`run_wallhaven`), el catálogo, Spotify y el
  instalador de herramientas, a demanda y fuera al minuto sin pedidos (`app/src/engine.rs`). Con la
  biblioteca real (`BAKIN_LIB=rust`) o en una copia de prueba con `BAKIN_QUEUE=rust`. **«Volver a bajar» y
  «Mejorar calidad» encolan** en Música nativa (`Library::queues`); favoritos, tags, reproducciones y
  playlists siguen al archivo nuevo y el viejo va a la Papelera.
* **Pantallas** (`gui/src/main_window/dl_view.rs`, `dl_data.rs`): Descargas (filas con sus botones,
  banner de pausa con el motivo y «Siguen …», «Hoy: n de m», registro de 400 líneas, vacío con
  «Descargar»; el anillo sigue a la cola), Convertir (soltar desde el Explorador con `ExternalPaths`,
  «Agregar archivos…», Imagen/Audio/Video y formato, progreso por archivo), el hub «Descargar» (cuatro
  secciones; «Un enlace» analiza, «Detectado», preset del sitio, «Descargar», «Seguir»). Capa 1
  `gui/tests/downloads.rs` (4).
* **Enlaces desde afuera** (`app/src/links.rs`): un Bakin por carpeta de datos (mutex + pipe con nombre;
  la copia de prueba tiene el suyo), `bakin://download?url=…` y `bakin://cookies`, portapapeles por
  `AddClipboardFormatListener` (opt-in, `bakin.clipboard`), el host de mensajería nativa de la extensión
  dentro de `bakin`. **Nada toca el registro** desde esta rama: registrar `bakin://` y el host es del
  instalador (β).
* **Smoke nativo**: C12 y C260–C265 con su número (cola propia, ✕ que mata el árbol, «YouTube frenó» 6 h,
  hub con Ctrl D, Convertir, cookies nunca en `/state`, el árbol ni los archivos de la copia); Ctrl D y
  «Buscar «q» para bajar» abren el hub (`hub`, ya no `dlg-pending`).
* **Hecho, segunda parte (2026-11-11; QA C270–C275):**
  * **El instalador de herramientas en Rust** (`core/src/tools.rs` › `install`, sobre `core/src/net.rs`):
    el SHA-256 del release primero, la descarga hasheada mientras llega a un `.download` en `tools/`,
    del zip **solo los nombres de la herramienta** (`member_for`: sin `..`, sin unidad, sin otro nombre),
    **tope de 500 MB por miembro contado al extraer**, una carpeta de staging que entra por renames (la
    vieja vuelve si el rename falla), nada queda de una instalación fallida o cancelada (`sweep` al
    arrancar). La actualización diaria de yt-dlp también es Rust (`ytdlp_maintenance`). HTTP: **WinHTTP**
    del sistema (sin crates nuevos: `windows` ya estaba; proxy y certificados de Windows, solo HTTPS a
    hosts conocidos). Una copia de prueba lee solo `BAKIN_NET_FIXTURES` (con `BAKIN_HOME`) y nunca sale
    a la red. 11 tests en `core/tests/tools_install.rs` (checksum malo, zip hostil, miembro gigante,
    cancelar, restos, solo HTTPS) + C270 en el smoke nativo (instala de archivos guardados; la carpeta de
    herramientas del usuario intacta). `tools_install`/`tools_check` ya no van al motor.
  * **Miniaturas por el shell con caché en disco** (OPT I2; `net::thumbs`): `<data>/cache/remote`, nombres
    SHA-1, ≤ 4 en paralelo, cada URL una vez, solo JPEG/PNG/WebP por sus bytes (≤ 4 MB), 200 MB con los
    más viejos afuera; la ventana las dibuja por clave del image cache (nunca una ruta). `catalog_thumbs`
    ya no va al motor. C273.
  * **Spotify fila por fila con «Otro…»** (`gui/src/main_window/dl_more.rs`): los `sp_track` del motor
    llegan por `spotify_events`; «revisar», «ya la tienes», «Otro…»/«Elegir…» («elegido a mano»),
    «Bajar (n)» con «hoy quedan» (C113), «Importar CSV…» por el diálogo de Windows.
  * **La grilla de Wallhaven en el hub** (la pieza `WallhavenGrid` con las miniaturas de la caché;
    orden como la web, «sketchy» opt-in, «Ya lo tienes» no se elige, «Bajar (n)» encola por ids). La
    búsqueda sigue en el motor hasta α7.
  * **Presets y Herramientas** como paneles del hub (el hub se ensancha a 720 px con una grilla o una
    lista; C111 nativo: el borde de arriba no se mueve): la lista de presets con «Usar por defecto»,
    «Editar», «Eliminar», «Nuevo», «Restaurar los de Bakin», «Registrar lo que ya tengo»; el editor
    (nombre, música/video, formato y calidad o resolución, carpeta, nombre de archivo, cookies,
    SponsorBlock). Herramientas con los textos de la web y el progreso por herramienta.
  * **Seguidos y la lateral de Descargas**: el resumen, «Configurar descargas…», «Herramientas»,
    «Seguidos (n)» con lo que trajo la última revisión, «Revisar», «Dejar de seguir», «Revisar todos
    ahora» (C97, C272, C275).
  * **Avisos de Windows** (`core/src/notify.rs`): la cola terminó o pausó y Bakin no es la ventana de
    adelante → toast con el AUMID `dev.bakin.desktop` (el de la app instalada), si «Avisos de Windows»
    está prendido. **Test-safe**: una copia escribe el aviso en `notifications.jsonl` y nada toca el
    registro; registrar el AUMID (acceso directo con `System.AppUserModel.ID`) es del instalador (β). C274.
  * **Smoke nativo**: C4, C14, C40, C42, C54, C64, C90 (búsqueda), C91, C92, C97, C106, C108, C111, C113,
    C121 con su número, más C270–C275 (el motor de la copia responde con `BAKIN_FAKE_YTMUSIC/SPOTIFY/
    WALLHAVEN`; el yt-dlp falso anota sus argumentos para C121). C93 (portadas del catálogo apagadas)
    queda en pytest: el interruptor es de Configuración (α7).
  * **`ebur128` contra ffmpeg (OPT D7): sin medir.** El crate no está en el registro local de cargo y
    esta sesión no tenía red (regla: nada de red), así que no se pudo compilar ni medir. Se sigue con
    ffmpeg `ebur128` (portado, `music::loudness`). Para decidir: con red, sumar `ebur128` a `core` detrás
    de un feature, medir CPU y tiempo por tema en la biblioteca generada (Go: `tools/`), y elegir por
    números; anotar acá.
* **Hecho, tercera parte (2026-11-11; QA C277–C289):** catálogo con mosaicos y páginas («Bajar todo», «← Resultados»), los filtros completos de Wallhaven, mover la carpeta de datos (acción `bakin::OpenDataFolder`), `compare.ps1 -Screen` (Descargas/Convertir/hub), la causa de C271 (foco del diálogo) con C271 en su orden natural; y adelantado de α7 P1: Wallhaven en Rust (`core::wallhaven`) según docs/research/2026-11-11-fondos-descargas.md (QA C280–C288: el disco dice «ya la tenés», id + medida, una sola pregunta, Selección, borrar varias con un Deshacer, las copiadas a mano piden sus tags después). El guardia del smoke salta solo con el Bakin instalado (C290); Configuración › «Mover…» y Cuentas › Wallhaven conectados (C291, C292). **Falta de α7 en esta línea:** la pantalla Imágenes y el visor (P4, P5), borrar varias desde Imágenes y la búsqueda con clave (sketchy) en Rust.
* **Falta** (sigue en α6): quitar `_run_media`/`_run_convert` del motor (el shell Tauri instalado los
  usa sin `BAKIN_QUEUE=rust`; se van en β, cuando la ventana nativa sea la instalada); el catálogo con
  álbumes/artistas en mosaicos que se abren y «Bajar todo» (la búsqueda de temas ya está); los filtros
  completos de Wallhaven (categorías, monitor, colecciones) y su búsqueda en Rust (α7); mover la carpeta
  de datos; comparar las pantallas enteras de Descargas/Convertir/hub con la web (`compare.ps1` no tiene
  modo de pantalla para ellas todavía: hace falta su página de referencia con los datos de muestra,
  como `-Music`); medir `ebur128` (arriba).

---

### 5.8 1.0-α7 «Imágenes, Wallhaven, Configuración y Apariencia»

| # | Ítem | Tamaño |
|---|---|---|
| P1 | **Wallhaven en Rust** (`reqwest` rustls con pool: OPT I1; cadencia 1,5 s, 429 → 1 h, `clean_filters` con sus tests, colecciones, seguir, descarga en streaming a `.part` + rename (I3), tags → `.bakin-meta.json`; miniaturas por el shell con caché en disco (I2). Es la última razón para que Python escriba meta (RYP §7). | L |
| P2 | ✅ (β parte 7, 2026-11-13, C560–C570) **LRCLIB y MusicBrainz + CAA en Rust** (1 req/s, 503 → pausa, Retry-After; query Lucene y ranking con tests). | M |
| P3 | **Respaldo / importar en Rust** (`zip`; misma allowlist y topes; merge de favoritas/plays/playlists; la vista previa con nombres y la lista blanca de la previa P5; **round-trip** con un zip exportado por Python). **Logs del shell** con redacción (`tracing` + filtro portado de `redact.py`; nivel por módulo, sin progreso línea a línea: OPT L3). | L |
| P4 | **Pantalla Imágenes** (PAR §4.2, §4.4, §4.5, §5.2, §6.1): scopes Todo/Favoritas/Eliminadas, Colecciones con «+» y ✕, Tags (nube, «Quitar filtro», botón `tags-fold` plegada), filtros Tipo/Fondos (orientación, resolución, **popover de 29 colores**, mismo color lo quita, × sin abrir) y Ordenar; grilla por filas con tiles (badges de tamaño, ♥, «Fondo N», `data-tone`, tick al hover), `L.square` para listas 100 % audio; **tiles de video**: fotograma a 0,5 s por ffmpeg al caché de miniaturas (GPUI no tiene `<video>`). | L |
| P5 | **Visor** (PAR §6.2): miniatura → archivo completo decodificado **reducido a la pantalla** (OPT A2), ♥/ⓘ/✕, ←/→ con carga de páginas, «{n} de {total}», controles que se desvanecen a 2,2 s, panel lateral (meta, «Abrir con…», «Poner de fondo…», «Mostrar en carpeta», «Eliminar», tags), audio pausa el player. **D8: video en el visor**: (a) «Abrir con…» + fotograma (S) o (b) reproducir dentro con Media Foundation a textura (L). Recomendación: (a) para la 1.0, (b) a 1.x. | M (+L si D8 = b) |
| P6 | **Fondos** (PAR §6.3, §6.4; `wallpaper.rs` ya es Rust): menú «Poner de fondo» construido en cada apertura (monitores consultados, R28), «Todos los monitores», «Ajustar encuadre» (`role=slider`, flechas, «Centrar»), «Pantalla de bloqueo» con rechazo recordado; **rutas solo dentro de la biblioteca** (SEC §8); fondo por monitor en JPEG q95 salvo bordes duros (OPT H3). Configuración › Fondos de pantalla (rotación por monitor, fuente, cadencia, orden, orientación, día/noche, «Que siga la portada», «Siguiente», «Pausar la rotación»). | M |
| P7 | **Configuración entera** (PAR §15): General (idioma, segundo plano, avisos, **Iniciar con Windows** vía `auto-launch`, extensión, portapapeles, copia de seguridad, datos de Bakin + «Mover…» + R30), Música (⏮⏭, fundido, volumen parejo con estado, EQ de 10 bandas dentro de su panel, salida, letras, MusicBrainz, modo mínimo), Atajos (grabación con `global-hotkey` pausado, «Sin atajo», conflictos, listas estáticas), Descargas (carpeta + «¿Mover tus descargas?», preset, límite diario, presets, herramientas, salud de cookies con la línea ámbar, tope horario, horario), Cuentas (cookies: estados y acciones; Wallhaven: usuario, clave que **se vacía siempre**), En tu casa (QR, código, «Cambiar el código», estado; el evento `lan` con error **ahora sí se muestra**, PAR §28.30), Consumo (+ % GPU y cuadros por minuto: OPT N5). Abre en la sección pedida y la enfoca. | XL → P7a General+Música+Atajos, P7b Descargas+Cuentas+En tu casa+Consumo |
| P8 | **Apariencia** (PLAN H.1, decisión 3 de §1): preajustes **Sobrio** (opaca, sin DWM, «el más liviano»), **Vidrio** (desenfoque de Windows `Blurred`/Mica), **Cristal** (+ refractar el escritorio), y **«Personalizado»** que abre: **Ventana** Opaca / Transparente / Desenfocada y cuánto (0–100 %); **Vidrio** niveles de glass-midas (sólido / esmerilado / refracción) e intensidad (`blur` sm–lg, `thickness` thin–thick, `tint` claro/oscuro, `saturation`); «Con el color de la portada» sigue. Preajuste por defecto = **D1**. En modo juego, siempre Sobrio (OPT B3). Opaca ⇒ `DISABLE_DIRECT_COMPOSITION` y «cambiar pide reabrir la ventana» (B5). Parámetros en un constant buffer, nunca compilar nada al mover un control (B6). Vidrio dinámico solo donde se mueve algo debajo (B2). | L |
| P9 | **«Refractar el escritorio»** (REF; OPT B4; SEC §11 como **contrato con test**): interruptor apagado por defecto con el texto «Bakin mira lo que hay detrás de su ventana para curvarlo»; DXGI Desktop Duplication en la capa (c) de Z2; solo cuando lo de atrás cambia (rectángulos sucios, eco descartado), espejo en GPU, media resolución, 30 fps (60 arrastrando), una captura para ventana y mini; se suelta oculta/minimizada/bandeja/tapada (`DWMWA_CLOAKED`)/bloqueo/UAC (`DXGI_ERROR_ACCESS_LOST` → reintento a los 2 s, no en bucle); no capturar con app a pantalla completa adelante (`SHQueryUserNotificationState`); RDP → sin refracción sin error; **la textura no se lee nunca a CPU** (test en CI: ningún `D3D11_USAGE_STAGING` en el módulo); **el smoke corre con el interruptor apagado**; `WDA_EXCLUDEFROMCAPTURE` solo en la capa de fondo (la interfaz se ve en OBS/Discord); se apaga solo en actualización mayor; párrafo en SECURITY.md. **D9**: si Z2 no dio «cero quieto, barato con juego», esto va a 1.0.x. | L |
| P10 | **Novedades, actualización, primer arranque, extensión** (PAR §19, §24.3): `#news-dialog` desde `changelog.json`, pastilla y diálogo de actualización (nunca sola, bloqueada con descarga en curso), `#welcome-dialog` en tres pasos **+ el aviso de privacidad del primer arranque** (PLAN 0.22.1, SEC §12.4: la tabla de qué sale de la PC), extensión. | M |
| P11 | **Pruebas**: `test_wallhaven.py`, `test_lyrics.py`, `test_musicbrainz.py`, `test_backup.py` portados; round-trip de respaldo Python↔Rust; checks de Imágenes/fondos/Configuración (C13, C21, C22, C27, C34, C44–C48, C57, C62, C65, C66, C72, C79, C83, C95, C100–C105, C111, C112) al cliente `native`; C122, C123, C124; R38. | L |

**Compuerta α7**: lo anterior en verde; el motor es solo `catalog_*` + `spotify_*` +
`read_text_file`; instalador medido; paridad §6 completa para Imágenes y Configuración.

**Hecho, parte B (2026-11-11, rama de agente; QA C310–C321):**
* **P7 🟡 Configuración nativa** (`gui/src/main_window/settings.rs` + `settings_view.rs`): las nueve
  secciones de la web, cada ajuste una vez y en su archivo de siempre (`ui-settings.json` por
  `bakin_core::settings`, port de `load/save/settings_set` con el test de C93 portado; `ui-state.json`;
  `media.json` y el horario por la cola; fundido/EQ/salida al reproductor; `hotkeys.json`; `mini.json`;
  `wallpapers.json`). Abre en la sección pedida o la última. «¿Mover tus descargas?» con mover / solo
  cambiar / cancelar y «Deshacer» (`relocate` por el host, fuera del hilo de la ventana). Lo que es de
  otras partes va por `SettingsHost` y, mientras no está, el control lo dice: «Iniciar con Windows» y
  el registro de atajos (bandeja/atajos), «Mover…» los datos de Bakin, el servidor de «En tu casa»,
  la copia de seguridad (P3). Cuentas › Wallhaven llama a `wallhaven_account_set`/`_clear` (la cola
  nativa todavía no los tiene: el error se muestra).
* **P8 ✅ Apariencia** (`gui/src/look.rs`): Sobrio / Vidrio / Cristal / «Personalizado» sobre los
  tokens de glass-midas; `Surface` y `Dialog` la siguen; la escarcha del fondo se rehace con
  `blur`/`saturation` (fuera del hilo); la ventana con `set_background_appearance`. **Desvío**:
  Vidrio = el vidrio de hoy sobre el fondo de Bakin (ventana opaca) y el desenfoque de Windows pasó a
  Cristal/Personalizado, porque un preajuste por defecto transparente cambiaba lo aprobado en Z2 y
  rompía la captura del smoke; **D1 sigue siendo del usuario** (`Preset::DEFAULT`). Modo juego →
  Sobrio. «Con el color de la portada» ya llega al fondo (C315).
* **P9 🟡 «Refractar el escritorio»**: el interruptor (apagado por defecto) y el **contrato con tests**
  (`gui/src/refract.rs`: cuándo se suelta, 30/60 fps, una captura compartida, reintento único a los
  2 s, apagado en actualización mayor, ningún staging en el módulo); la captura DXGI en sí no está
  (D9 → 1.0.x); Apariencia lo dice. Párrafo en SECURITY.md.
* **P10 🟡 primer arranque**: la guía en cuatro pasos (idioma las veces que haga falta, carpeta,
  carpetas de música con «Quitar», mapa, **«Qué sale de tu PC»**); en una copia de prueba solo con
  `BAKIN_WELCOME=1`. Falta de P10: novedades, actualización y extensión (otras partes).
* Con la capa de sistema de β (merge de `dev`, 826fc1d): Atajos usa `hotkeys_get/set/pause` y General
  › «Iniciar con Windows» `autolaunch_get/set` (con su `note`) por `bakin_ui::system::call`; «Mover…»
  los datos despacha `bakin::OpenDataFolder` cuando la app la tenga (rama de A) y si no queda
  deshabilitado con su motivo. Smoke nativo completo: 127 ok.
* **β parte 2 (2026-11-11, rama de agente; QA C390–C399)**: P6 «Configuración › Fondos» rota de verdad
  (`core::rotation`: lee `wallpapers.json` en cada vuelta, primera foto al activar, «Siguiente fondo» y
  **«Volver al anterior»**, un fondo puesto desde Windows **detiene** ese monitor y avisa, carpeta borrada o
  sin fotos lo dice bajo el monitor; con un monitor rotando, cerrar deja Bakin en la bandeja). **P10 ✅**:
  Novedades después de actualizar (una vez, nunca en el primer arranque; la versión la abre), la pastilla
  «Actualizar a X» con su diálogo (qué pasa, la música, la descarga en curso, «Al salir de Bakin», versión
  solo con instalador) y «Extensión del navegador…» (a qué Bakin habla; «Usar este Bakin»). Copias de prueba:
  nada de Windows (fondo, AUMID, claves de native messaging: falsos bajo `BAKIN_HOME`).
* Textos nuevos en inglés: `core/src/i18n_native.rs` (a mano; se buscan después de la tabla de en.js).

**Hecho, parte C (2026-11-12, rama de agente; QA C450–C461):**
* **P4 ✅ Imágenes nativa** (`gui/src/main_window/photos.rs` + `photos_view.rs` + `photo_data.rs`): la
  grilla virtual de mosaicos 16:9 (`PhotoTile`: tamaño, ♥, «Fondo N», tilde al pasar), Tipo / Forma /
  Resolución mínima / Color (29) / Ordenar recordados (`ph.*`), «Nada coincide» con «Quitar los
  filtros», elegir varias (tilde, Shift, Ctrl+A, Esc) con la barra, ♥ y tags a varias, «Eliminadas»
  propia. `Library` suma `photo_list` / `photo_call` / `on_disk_change`; la biblioteca real
  (`app/src/library.rs`) lee el índice, **arranca el vigía de carpetas** (lo borrado o copiado desde el
  Explorador aparece o se va solo) y mide los colores en segundo plano; la de muestra tiene 260
  imágenes generadas. **Desvío**: tiles de video sin fotograma todavía (cara lisa con «MP4»; D8 sigue).
* **P5 ✅ Visor** sobre toda la ventana con el `PhotoViewer` del kit: la imagen decodificada a la medida
  dibujada, ← → (sin flecha en los extremos), I, F, Supr, Esc, barras que se desvanecen a 2,2 s,
  detalles con la línea de Wallhaven (id y medida); «Abrir con…» (la lista de Windows; nunca en una
  copia de prueba).
* **P6 🟡 Fondos**: menú del clic derecho con las acciones de la foto y «Poner de fondo en» cada
  monitor (leídos al abrir), «Todos», «Ajustar encuadre…» (`CropBox`, guarda `focus` y lo pone),
  pantalla de bloqueo con rechazo recordado; «Fondo N» = lo último que Bakin puso en cada monitor
  (`wallpapers.json` › `shown`, la misma entrada que escribe la rotación).
* **Borrar varias** (regla 5): fotos por `library_delete` y fondos de Wallhaven por `wh_delete`, una
  pregunta, **un solo «Deshacer»** (`ToastAction::UndoPhotos`).
* **«Volver a bajar en otra medida…»** (regla 2): dice qué medidas tenés, ofrece original / monitores /
  4K / 1440p / 1080p, Llenar / Entera con el aviso de recorte; otra medida va al lado sin preguntar
  (`wallhaven::HERE`), la misma pregunta una vez.
* **Selección del hub**: tilde por fila, «Medida…» y «Modo…» para las tildadas o para todas (C460).
* **P1 ✅ búsqueda en Rust** (`core::wallhaven::{search, collection, my_collections, clean_filters}`,
  `app/src/wh_search.rs`): `wallhaven_search` / `_collection` / `_my_collections` / `_account` ya no
  pasan por el motor; la clave sale del Administrador de credenciales (la misma entrada que Python;
  una copia de prueba tiene la suya), va solo en `X-API-Key` (nunca en la URL, una respuesta o un
  log; con clave WinHTTP no sigue redirecciones); 1,5 s entre pedidos, 429 para, nunca NSFW. Los
  seguidos (`wh_ids`) también buscan en Rust. Siguen en el motor: guardar/olvidar la cuenta.
**Hecho, β parte 3 (2026-11-11, rama de agente; QA C420–C440):**
* **P3 ✅ respaldo en Rust** (`core/src/backup.rs`, feature `backup`): exportar, la vista previa con
  `review` y avisos (otra versión, ya importada, archivos ilegibles) e importar, con las reglas de
  `backup.py` (allowlist, topes, `NEVER_IMPORTED`, presets con cookies apagadas, copia previa,
  `imported.json`); **nuevo**: «Deshacer la última importación» con un diario exacto
  (`backups/undo-*`), que pregunta si algo cambió después. Los 13 tests de pytest portados + 4
  nuevos; round-trip Python↔Rust (`tests/test_backup_parity.py`). Configuración › General lo usa
  (`settings_backup.rs`; `SettingsHost::backup`, solo donde el binario escribe los datos). Falta de
  P3: los logs del shell con `tracing`.
* **P7b «En tu casa» ✅ nativo**: `lan.rs` y la página del teléfono se mudaron a `bakin-core`
  (feature `lan`; el shell Tauri los usa desde ahí); `app/src/home.rs` le da la biblioteca del
  índice y el núcleo de música, ★/reproducciones, portadas del caché, letras, y los enlaces del
  celular a la **cola nativa** con aviso de Windows. Código de 12 en la bóveda (`lan-code`, el mismo
  de la app instalada) y en el redactor; límite por dirección y global; QR del kit; error visible.
  Copias de prueba: solo 127.0.0.1 y solo con `BAKIN_LAN_TEST=1`.
* **B2: `release.ps1`** arma `Bakin_<v>_x64-native.zip` (bakin.exe con `BAKIN_VERSION`), lo firma con
  la clave del updater por la CLI de Tauri y agrega `windows-x86_64-zip` al `latest.json`;
  `-DryRun -Out <temp> -NativeExe <exe>` con clave de la corrida (`tools/updatetest sign`) y
  verificación con `bakin-core-probe update-verify` (`tests/test_release_dryrun.py`).

---

### 5.9 1.0-β «Cierre» — 🟡 (B2 🟡 y B7 ✅ en lo nativo, 2026-11-11)

| # | Ítem | Tamaño |
|---|---|---|
| B1 | **Chrome y ciclo de vida sin Tauri** (PAR §1): cerrar con trabajo y «Seguir con la ventana cerrada» apagado → «Hay una descarga en curso»; con KeepAlive o rotación: la ventana se oculta (sin WebView no hace falta destruirla a los 20 s; se sueltan caché y atlas: I8); reapertura por bandeja/segunda instancia/enlace/atajo con `bring_to_front()`; `--background`; «Salir de Bakin» guarda y cierra el motor; `app_restart`. | M |
| B2 | **Integración de sistema sin Tauri** (OPT decisión 3; GPUI «Integración con el sistema»): `tray-icon`+`muda` (α2), `global-hotkey` (sin `tauri-plugin-global-shortcut`; copias de prueba nunca registran), `auto-launch`, notificaciones con AUMID (`gpui-pre`) o `tauri-winrt-notification` suelto, instancia única (α6), `bakin://` (α6), **updater propio**: `latest.json` + `minisign-verify` + NSIS `/S`, «bajar en segundo plano, instalar al cerrar» (OPT M2), nunca con descarga en curso, misma clave pública; SMTC igual. Sin tao/wry/webview2-com: **desaparece el runtime WebView2 del instalador**. **🟡 2026-11-11** (QA C350–C366): bandeja de la ventana principal (`app/src/tray.rs`, compartida con el mini; se va al salir), atajos con `global-hotkey` (`core::hotkeys`: el mismo `hotkeys.json`; uno tomado por otro programa se guarda, se avisa y se reintenta), «Iniciar con Windows» (`core::autolaunch`: el mismo valor `Run\Bakin`, Administrador de tareas y exe movido), `--background`, segunda instancia que muestra la primera, y el **updater propio** (`core::update` + `app/src/update.rs`: `latest.json` de Tauri con la clave nueva `windows-x86_64-zip`, verificación igual al plugin 2.14, descarga a `.part`, instala solo con OK, pregunta con música, nunca con descarga en curso, «al salir» opcional, `--apply-update` con vuelta atrás). Pantallas: `bakin_ui::system` (Configuración la conecta B). Copias de prueba: todo falso bajo `BAKIN_HOME`. **β parte 2 (2026-11-11, QA C390–C399)**: el mini y la rotación de fondos dentro del binario principal (`app/src/system_beta2.rs`, `core::rotation` + `core::wallpaper` de A), notificaciones con AUMID (registro solo desde el Bakin instalado, junto a `uninstall.exe`), Novedades, pastilla y diálogo de actualización, el host de la extensión con su diálogo. **Falta**: `bakin://` en el instalador, `release.ps1` arma el zip firmado y la clave `windows-x86_64-zip` en `latest.json`, quitar el WebView2 del instalador (B3), clic en un aviso que abra Bakin (activador COM). | L |
| B2 | **Integración de sistema sin Tauri** (OPT decisión 3; GPUI «Integración con el sistema»): `tray-icon`+`muda` (α2), `global-hotkey` (sin `tauri-plugin-global-shortcut`; copias de prueba nunca registran), `auto-launch`, notificaciones con AUMID (`gpui-pre`) o `tauri-winrt-notification` suelto, instancia única (α6), `bakin://` (α6), **updater propio**: `latest.json` + `minisign-verify` + NSIS `/S`, «bajar en segundo plano, instalar al cerrar» (OPT M2), nunca con descarga en curso, misma clave pública; SMTC igual. Sin tao/wry/webview2-com: **desaparece el runtime WebView2 del instalador**. **🟡 2026-11-11** (QA C350–C366): bandeja de la ventana principal (`app/src/tray.rs`, compartida con el mini; se va al salir), atajos con `global-hotkey` (`core::hotkeys`: el mismo `hotkeys.json`; uno tomado por otro programa se guarda, se avisa y se reintenta), «Iniciar con Windows» (`core::autolaunch`: el mismo valor `Run\Bakin`, Administrador de tareas y exe movido), `--background`, segunda instancia que muestra la primera, y el **updater propio** (`core::update` + `app/src/update.rs`: `latest.json` de Tauri con la clave nueva `windows-x86_64-zip`, verificación igual al plugin 2.14, descarga a `.part`, instala solo con OK, pregunta con música, nunca con descarga en curso, «al salir» opcional, `--apply-update` con vuelta atrás). Pantallas: `bakin_ui::system` (Configuración la conecta B). Copias de prueba: todo falso bajo `BAKIN_HOME`. **Falta**: notificaciones con AUMID, `bakin://` en el instalador, el mini y la rotación dentro del binario principal (B1/α7) (`release.ps1` ya arma el zip firmado y la clave `windows-x86_64-zip`, C440), quitar el WebView2 del instalador (B3). | L |
| B3 | **Borrar lo viejo**: `desktop/src-tauri` (menos lo que migró a `core`/`app`), `desktop/ui/*.html/js/css` (el `vendor/glass-midas` queda como fuente de tokens hasta que D13 lo reemplace), cliente `web` del smoke, `axe-core`, `WEBVIEW2_USER_DATA_FOLDER`, flags `BAKIN_LIB`/`BAKIN_QUEUE`; `window_open_mb` deja de ser `warn_only`; `docs/QA.md` sin ningún «→ A» que dependa de WebView; H.4 revisado (lo que ya no existe se quita, lo que sigue se testea). | M |
| B4 | **Motor `bakin-catalog`** (RYP §9): venv limpia y reproducible (OPT G2), sin Pillow/mutagen/`cryptography`, PyInstaller onedir con el bootloader propio, `METHODS` reducido, `catalog_hourly`/`catalog_covers` por parámetro, `migrate.run()` fuera; vuelve a **MIT**; `packaging/notices.py` simplificado; `THIRD-PARTY-NOTICES.md` con Apache-2.0 de gpui/gpui-kit. | M |
| B5 | **Seguridad con la 1.0** (SEC §12 «Con la 1.0»): contrato de captura (P9) verificado; **panic aislado en el decodificador** (R39: hilo con `catch_unwind` y `panic = "unwind"` o «saltar tema»); `resolve`/`is_inside`/`check_new_folder`/allowlists portados con tests; `cargo deny`; **D11 SignPath** (Authenticode: con captura a bordo la firma deja de ser reputación); **D12 clave del updater** (H.5: dónde está la copia, plan de rotación «un release firmado con la vieja que trae la nueva»); `pre-push` que impida empujar `bak` a un remoto que no sea el privado (SEC §10). | M |
| B6 | **Accesibilidad** (GPUI «Lectores de pantalla»; TEST §3.2): **D10**: AccessKit de `gpui-pre` si no paniquea con Narrador/NVDA, si no `Application::inaccessible()` y «límite conocido» en Novedades; reglas propias sobre `/tree` (nombres, Tab, un modal, Esc, contraste, reduce-motion) como C103 nativo en todas las pantallas; pasada manual con Accessibility Insights FastPass; teclado completo (PAR §21, §27.1). C125. | M |
| B7 | ✅ (nativo, 2026-11-11: `update-test.ps1` + `tools/updatetest` en Go, servidor local y clave de la corrida; C361–C366; falta H.6) **H.3 prueba de actualización** (`packaging/update-test.ps1`: instala N−1 en copia, `latest.json` local, actualiza a N, cola y reproductor siguen; C19, R25 → A; con `-WithUpdateTest`). **H.6**: Python 3.14 + bootloader; `gpui-pre` se sube **a propósito** cada tanto con el OK, nunca `git = main`. | M |
| B8 | **Presupuestos en verde en release** (§2 + PLAN §5): `cargo bloat --release` una vez (OPT M3); instalador ≤ 40 MB; Defender limpio; CI del repo público mide cada release con la biblioteca generada y publica la tabla (OPT M5). | S |
| B9 | **Lo P2/P3 de OPT que entre en el tiempo** (no bloquean): `tokio current_thread` para el servidor (J4), JSON compacto (L2), respaldo en streaming (L4), eventos del motor en lotes (G6), prefetch del catálogo. | S cada uno |
| B10 | **Novedades 1.0**: `CHANGELOG.md` › `## 1.0.0 — <fecha>` desde NOV + lo que trae la interfaz nativa (una línea por cosa, «tú», sin jerga): «Bakin es ahora una app nativa: abre en menos de un segundo y usa menos de 100 MB», «Apariencia: Sobrio, Vidrio o Cristal, y «Personalizado»», «Refractar el escritorio (opcional)», «Modo juego automático», «Modo mínimo que pesa menos de 50 MB», «Ya no necesita WebView2», «Límites conocidos» (video en el visor según D8; lectores de pantalla según D10). Versión 1.0.0 en los lugares que queden (`bakin/__init__.py`, `pyproject.toml`, `desktop/app/Cargo.toml`, `desktop/core`, `desktop/ui`; el test de «versión en 5 lugares» se actualiza). | S |
| B11 | **Docs al día**: `README.md`, `SECURITY.md` (párrafo de captura), `docs/ARCHITECTURE-BACKGROUND.md`, `docs/DESIGN.md` (GPUI y Apariencia), `docs/QA.md` (columna «nativo»), `docs/PLAN.md`, `docs/HANDOFF.md` › Cómo seguir (release sin Tauri), `export-public.ps1` (excluye `docs/research/`). | S |
| B13 | **Revisión visual exhaustiva** (pedido del usuario, 2026-11-07: «revisar CADA detalle, hasta el más mínimo»): con todas las pantallas en GPUI, **2–3 smokes nativos a la vez** (copias aisladas: su `BAKIN_HOME`, su puerto de sonda, la biblioteca de muestra) que recorren cada pantalla, diálogo, menú, estado vacío y aviso de la checklist de paridad (§6) en 3 anchos (1280/980/720), vertical, 100 % y 150 %, español e inglés, cada preajuste de Apariencia, y sacan una captura de cada estado (`/screenshot`, sin mover el mouse ni robar el foco). Después, **varios agentes revisores en paralelo**, uno por área (Música, Imágenes, Descargas y hub, Configuración, mini y reproductor, textos e inglés, accesibilidad), comparan cada captura contra la checklist, `docs/DESIGN.md` y la app actual: alineación al píxel, cortes, espacios, tamaños de clic, contraste, textos («tú», sin jerga), consistencia entre pantallas. Cada hallazgo → arreglo + escenario en QA + chequeo; se repite hasta una pasada sin hallazgos. El usuario ve las capturas finales antes de la 1.0.0. | L |
| B12 | **CI**: `cargo test -p bakin-ui --features test-support` en el job `test`; job `smoke-native` experimental con `continue-on-error` (WARP; `GPUI_DISABLE_DIRECT_COMPOSITION=1` de fallback; sube `diff.png` y `/tree`) (TEST §6); `cargo audit`/`pip-audit`; acciones por SHA (A10). | S |

**Hecho, β parte 4 (2026-11-12, rama de agente; QA C485–C499): el instalador nativo.**
* **Decisión: NSIS, no WiX.** Es lo que `release.ps1` ya maneja (el `makensis` de Tauri en
  `%LOCALAPPDATA%\tauri\NSIS` o el del PATH), es por usuario sin admin como la 0.24, toma los
  mismos interruptores que el updater de Tauri (`/P /UPDATE /R /ARGS /S /D=`) — así la 0.24 puede
  actualizarse a la 1.0 con su propio updater cuando B3 cambie la clave `windows-x86_64` — y usa
  las mismas claves (`Uninstall\Bakin`, `BladeHoly\Bakin`): la 1.0 se instala **encima** de la
  0.24 en su carpeta. WiX (MSI) pedía otra herramienta, una tabla de componentes y otro esquema de
  actualización (`MajorUpgrade` no ve una instalación NSIS).
* `packaging/installer/bakin.nsi` (+ `build-installer.ps1`): por usuario, menú Inicio con el AUMID,
  «Aplicaciones», `bakin://`, el host de la extensión (manifiestos junto al exe con `..\bakin.exe`),
  sin WebView2. Actualiza la 0.24 en su lugar: se van `bakin-desktop.exe`, su motor y su perfil de
  WebView2; los accesos (menú, escritorio, barra de tareas), «Iniciar con Windows», `bakin://` y la
  extensión pasan a `bakin.exe`; los datos no se tocan. Instalación **con vuelta atrás**: desempaca
  en `.install-new`, cierra Bakin (pregunta con ventana), mueve lo viejo a `.install-old` y lo nuevo
  a su lugar, y si algo falla deja todo como estaba; una instalación cortada se termina o se deshace
  al volver a correrlo. Bakin movido a mano: avisa y se instala en la carpeta de siempre.
  Desinstalar **pregunta** si borrar los datos (no por defecto; en silencio solo con `/DELETEDATA`):
  `bakin --forget-data` los manda a la Papelera, borra la bóveda y nunca toca una carpeta de
  descargas o de la biblioteca que esté adentro. Cada desinstalador quita solo lo que apunta a él.
* Prueba: `pwsh -File packaging/install-test.ps1` (en silencio, todo dentro de
  `%TEMP%\bakin-install-test-*` con `/TESTROOT`: claves bajo `HKCU\Software\BakinTest\…`, menú,
  escritorio, barra y `%LOCALAPPDATA%` falsos; compara el estado real antes y después).
  `release.ps1 -DryRun` arma y firma el instalador con la clave de la corrida; la release real lo
  firma con la del updater y lo sube (el feed sigue con el de Tauri hasta B3).
* **Clic en un aviso → Bakin** (activación por protocolo con el AUMID: `bakin://show`, sin COM; la
  segunda instancia le pasa el primer plano a la que corre). **Logs del shell** (P3 ✅):
  `logs/shell.log` con `tracing` + `log`, 2 MB × 3, todo por el redactor (que ahora también tapa
  `Authorization:`, tokens en URLs, líneas de cookies.txt; mismas reglas en `redact.py`).
* **Queda para la prueba a mano del usuario** (no se puede automatizar sin tocar su sesión): instalar
  de verdad encima de su 0.24 en `C:\Bakin` (con su OK, sin música), un aviso real y su clic, el
  instalador con ventana (las preguntas y el «moviste Bakin»), la extensión en Brave con el
  manifiesto relativo, y desinstalar en una cuenta de prueba.

**Hecho, β parte 5 (2026-11-12, rama de agente; QA C510–C515):**
* **B4 🟡 `bakin-catalog`** — en Python, como dicen §3, RYP §9 y X34 (el pedido decía «en Rust»; se
  siguió este PLAN: un cliente InnerTube propio en Rust es frágil y `rustypipe` es GPL-3, D15). El
  motor del binario nativo es `bakin.catalog_engine` (`catalog_search`, `catalog_page`,
  `catalog_links`, `spotify_resolve`, `spotify_cancel`, `read_text_file`): sin migraciones, sin
  archivo de ajustes (el tope por hora llega en cada llamada), sin Pillow/mutagen/cryptography
  (test); `bakin/catalog.py` es el código común con el motor de Tauri, así que responden igual
  (tests de paridad sobre el catálogo grabado `tests/fixtures/catalog`, `BAKIN_NET_FIXTURES`).
  El shell marca «ya lo tienes», pone los enlaces en su cola y dice qué pasó con cada tarjeta. La
  pausa por 429/bot, las pedidas de la hora y las respuestas (mismos TTL) quedan en disco: un motor
  que se cerró al minuto no vuelve a preguntar. Lo específico: sin resultados dice qué probar; el
  mismo tema de otra fuente se marca (`same_as`), no se esconde; un sitio lento (15 s) se dice; muchas
  a la vez se dicen, nunca se niegan. Lo que el motor viejo todavía hacía para el nativo pasó a Rust:
  enlaces y seguidos de Wallhaven (`wallhaven::parse_url`/`clean_job`) y guardar/olvidar la cuenta de
  Wallhaven. `packaging/build-catalog.ps1` + `requirements-catalog.txt` (los pins del motor menos
  Pillow/mutagen) congelan `bakin-catalog.exe`; el nativo lo busca en `engine\bakin-catalog\`.
  **Falta de B4**: que el instalador nativo lo lleve (rama del instalador), `notices.py` y
  `THIRD-PARTY-NOTICES.md` (Apache-2.0 de gpui), medir `engine_mb`.
* **Smoke**: «Invalid window handle» es **el redibujado de GPUI**, no el cursor ni código de Bakin:
  GPUI quita una ventana de su lista recién cuando procesa un mensaje que postea en `WM_DESTROY`, y
  en ese hueco su hilo de VSync hace `RedrawWindow(…).log_err()` a cada ventana de la lista
  (`gpui-pre-windows` `platform.rs:502` en 0.3.11; lo mismo un `post_message`) y le pega al HWND
  muerto. Es inofensivo (la llamada falla y nada más) y no se puede evitar desde Bakin sin parchear
  GPUI, así que la sonda («sin pánicos ni errores») y `logs/shell.log` dejan afuera **solo** ese
  registro: `0x80070578` desde ese archivo (`bakin_ui::window::is_gpui_redraw_of_a_closed_window`,
  con test); cualquier otro error sigue contando. El mini del binario principal sigue mostrando la
  ventana al toque (C395). En `bakin --mini` la ventana que sigue al ⤢ espera a que GPUI suelte la
  del mini (`remove_then`) y usa `QuitMode::Explicit` (la bandeja ya lo mantenía vivo solo en el
  comentario). El «Tab recorrió 36 de 37» de Imágenes era el «Deshacer» del
  aviso de C461 que se iba a los 8 s mientras Tab recorría: el chequeo cuenta solo lo que sigue ahí
  (y saltea una parada que se fue antes de su captura); `/ring` captura hasta que dos capturas
  coinciden (el `search-reopen` de la galería, una vez sin anillo en una PC ocupada); C460 espera el
  cambio en vez de 300 ms (C516). **Verificado 2026-11-13** (con `dev` ab77d48): cargo workspace 661,
  pytest 652, smoke nativo completo 3 veces seguidas 195/195. Falta de B4 lo de arriba (lo hace B3).

**Hecho, β parte 6 (2026-11-13, rama de agente; QA C530–C538): el cambio de mando (B3, primera mitad).**
* **De lo general a lo particular: qué vive un usuario de la 0.24 cuando llega la 1.0.** Su Bakin le
  ofrece «Bakin 1.0 está disponible» como siempre; «Actualizar ahora» baja el instalador nativo (la
  clave `windows-x86_64` del feed, firmado con la misma clave), la 0.24 se cierra (la música se corta:
  la 0.24 ya publicada no puede preguntar) y el instalador la reemplaza en su carpeta; la 1.0 abre sola
  con los argumentos que tenía la 0.24 (`--background` → bandeja) y muestra Novedades desde la versión
  que vio (C533). Sus datos, ajustes, atajos, seguidos, presets, la cola y la vista siguen (C531, C532);
  el acceso anclado, el del escritorio y el del menú abren `bakin.exe` (C534); si algo falla a mitad,
  la 0.24 queda como estaba, lo dice y vuelve a abrir (C536); una descarga alterada o cortada no corre
  nada (C535).
* **`bakin` es el producto**: biblioteca, reproductor y cola reales sin ninguna variable; la muestra
  solo con `BAKIN_SAMPLE=1` en una copia de prueba (`main.rs` › `mode`); `BAKIN_LIB` ya no existe para
  el nativo (el motor lo sigue recibiendo: el índice nativo es el dueño del meta, R41); la versión de la
  barra es la del binario (decía «v0.25.0»); `ui-state.json` lo escribe la 1.0 (antes, solo lectura).
* **Decisión: la 1.0 lleva el motor Python** como sidecar a demanda (PLAN §1.6, §3, B4, D15): solo el
  catálogo de YouTube Music, los nombres de Spotify (+ CSV), preparar trabajos de Wallhaven de seguidos y
  enlaces (corren en Rust) y guardar/olvidar la clave de Wallhaven. Descargas, conversiones, búsquedas,
  herramientas, `_run_media`/`_run_convert` del lado nativo: Rust. El instalador y el zip nativo lo
  traen en `engine\`; MusicBrainz y LRCLIB los porta otra rama. **Hecho (2026-11-13, C539, C540):**
  el instalador y el zip llevan solo `bakin-catalog` (`build-catalog.ps1`, MIT) en
  `engine\bakin-catalog\` (`build-installer.ps1 -CatalogDir`, `release.ps1 -CatalogDir`, `release.yml`);
  `bakin-engine.exe` (GPL por mutagen) ya no se envía y una 0.24 actualizada no lo conserva.
  `notices.py` lista los crates de `bakin` (antes, los de `bakin-desktop`: Tauri, wry) y los paquetes
  de `requirements-catalog.txt` + lo que PyInstaller juntó (13, nada GPL). **`engine_mb` medido:**
  `bakin-catalog.exe` 23,7 MB en disco; corriendo, 26 MB privados (40 MB de working set) en reposo y
  después de una búsqueda del catálogo grabado (sin red): dentro del presupuesto de 30.
* **Publicación**: `release.ps1` y `release.yml` ya no compilan Tauri; publican
  `Bakin_<v>_x64-setup.exe` (instalador nativo, `windows-x86_64`) y `Bakin_<v>_x64-native.zip` (`bakin.exe`
  + `engine\`, `windows-x86_64-zip`); el release corre el smoke nativo y `install-test.ps1`. El feed se
  prueba con `tools/updatetest tauri024` (hace los pasos de tauri-plugin-updater 2.14: target, firma,
  exe, `/P /UPDATE /R /ARGS`), en `install-test.ps1` y en `release.ps1 -DryRun`. El instalador en modo
  prueba es siempre silencioso y anota en `would-run.txt` lo que abriría.
* **Lo que B3 borrará (lista; no se borra nada hasta después de la prueba a mano del usuario):**
  `desktop/src-tauri/src` y `Cargo.toml` del miembro `src-tauri` (Tauri, wry, WebView2), `tauri.conf.json`
  (antes: mover la versión a `desktop/app/Cargo.toml` y que `release.ps1`, `release.yml`,
  `build-installer.ps1` y `build-engine.ps1` la lean de ahí), `capabilities/`, `desktop/ui/*.html/js/css`
  (queda `vendor/glass-midas` y `ui/changelog.json`, que lee Novedades), `desktop/package.json` salvo el
  CLI de Tauri para `tauri signer sign` (o reemplazarlo por `tools/updatetest sign` con la clave real),
  el cliente web del smoke (`ui-smoke.mjs` sin `native`, el modo web de `ui-smoke.ps1`,
  `WEBVIEW2_USER_DATA_FOLDER`, `cdp.conf.json`), `axe-core`, `BAKIN_LIB`/`BAKIN_QUEUE` en el motor y en
  `src-tauri` (con su `rust-lib`/`rust-queue`), los métodos de la cola y la biblioteca del motor que solo
  usaba el shell de Tauri (`run_media`, `run_convert`, `run_expand`, `library_*`, `music_*` de Python que
  el nativo ya no llama), `packaging/goldens` web si quedan, los checks web de `docs/QA.md` («→ A» de
  WebView). **Antes de borrar hay que mover**: ~~los íconos~~ (ya movidos el 2026-12-07 a `assets/brand/icons`, D19),
  `engine-dist` (lo usan `build-engine.ps1` y el instalador) y el `target-dir` (`.cargo/config.toml`
  apunta a `src-tauri/target`; los scripts lo buscan ahí). `window_open_mb` deja de ser `warn_only`.
**Hecho, B3 (2026-12-07, rama de agente):** se borró `desktop/src-tauri` entero, `desktop/ui/*.html/js/css`
(quedan `vendor/glass-midas`, `i18n/en.js`, `tokens.css` y `changelog.json`, que lee el build), el
cliente web de `ui-smoke.mjs` y el modo web de `ui-smoke.ps1` (`-Native` se acepta y no cambia nada),
`axe-core` (`desktop/package.json` queda solo con la CLI de Tauri para `tauri signer sign`),
`css_lint.py`/`tokenize_*.py`, `BAKIN_LIB`/`BAKIN_QUEUE` del motor Python y sus métodos que solo usaba
el shell (`run_media`, `run_expand`, `run_wallhaven`, `run_convert`, `job_cancel`, `queue_take`,
`library_reload`; `follow_prepare`/`wallhaven_follow_prepare` quedan internos). Antes se movió: el
`target-dir` a `desktop/target`, `engine-dist` a `desktop/engine-dist` y la versión a
`desktop/app/Cargo.toml` (la leen `release.ps1`, `release.yml`, `build-installer.ps1`,
`build-engine.ps1`, `build.rs` y el test de versiones). `window_open_mb` ya no es `warn_only`; en
`docs/QA.md` las filas que solo cubría el smoke web lo dicen («**B3:** … → A (nativo)») y las que eran
solo de Tauri/WebView dicen que no queda nada que probar. **Queda (sin decidir en este PLAN):** los
`library_*`/`music_*` y el resto de `bakin/service.py`/`sidecar.py` (los usan los tests de paridad
del port a Rust), `build-engine.ps1` + `requirements-engine.txt`, `tools/b13shots` con su lado web
(el script ya corre solo nativo), las páginas de `desktop/gui/reference` (enlazan `../../ui/app.css`,
que ya no está), `docs/ARCHITECTURE-BACKGROUND.md` (B11) y el repaso de H.4.
**Hecho, β parte 7 (2026-11-13, rama de agente; QA C560–C570): MusicBrainz y LRCLIB nativos.**
* `core::musicbrainz` (Lucene, `pick` + hasta 3 candidatos, mejor release, limitador compartido de
  1 req/s con las portadas, 503/429 = un minuto sin pedir nada o su Retry-After) y LRCLIB en
  `media::lyrics` (`lookup`, `save` en los mismos archivos que el motor, `Hold` tras un 429);
  `net::Fetch::request` (estado, Content-Type, Retry-After, User-Agent propio, 15 s de tope con la
  resolución de nombres incluida). Tests de `test_musicbrainz.py` y de las búsquedas de
  `test_lyrics.py` portados. `app/src/lookups.rs`: hilos propios, nada sale con el ajuste apagado,
  sin conexión corta la corrida entera con el motivo, portadas en memoria con tope (48 MB).
* Pantalla: «Buscar en MusicBrainz» en «Limpiar títulos y artistas» (también desde el ⋯ de la
  selección): con el ajuste apagado explica qué se manda y ofrece «Prender y buscar»; lo que solo
  completa viene tildado, lo que cambiaría tus tags dice «revisar»; «Otra opción (n de m)»;
  «Detener»; «Deshacer lo último (n)»; un archivo cambiado afuera desde que se abrió la lista no se
  toca. Panel de letra: «Buscar en LRCLIB» pregunta una vez, «Buscando…», «LRCLIB tampoco la tiene»,
  sin conexión al toque; «Buscar siempre» busca sola una vez por tema. Configuración › General ›
  «Qué sale de tu PC» con el estado de cada interruptor.
* Pruebas: `BAKIN_NET_FIXTURES/lookups.json` (respuestas por URL y query) y `requests.jsonl`;
  smoke C560–C567 con la biblioteca real y tres temas generados (`tests/fixtures/core/audio`).

**Hecho, revisión β de seguridad y accesibilidad (2026-11-13, rama de agente; QA C580–C600;
`docs/research/2026-11-13-revision-beta.md`).** B5: un arranque con `bakin://` se queda solo con
sus enlaces (`--forget-data`/`--apply-update` colados por un `%1` sin escapar) y el plan del helper
tiene que ser el propio; el updater ata la versión (el `file:` firmado por `tauri signer`) y ya no
acepta un exe más viejo (el chequeo estaba invertido), desempaqueta los bytes verificados; NSIS del
CI verificado archivo por archivo (`get-nsis.ps1`, `nsis-3.13.sha256`), sin caché en el build del
release; respaldo con tope por bytes leídos; presets sin `..` en la carpeta ni sintaxis de yt-dlp
que escape; instalador que nunca mueve cosas del usuario; «En tu casa» con chequeo de `Host` y sin
enlaces del teléfono a la propia PC; portapapeles acotado, bóveda a prueba de pánicos, redactor más
amplio fuera del log, tope de descarga de herramientas, pipe `FIRST_PIPE_INSTANCE`. B6: el control
enfocado se queda con sus teclas en Música, nombres para el lector en botones de ícono y campos,
toasts y «N seleccionadas» como regiones vivas (gpui-pre 0.3.11 trae AccessKit **prendido**: D10
queda en «probar con Narrador»). **Falta de B5/B6** (a ROADMAP › 1.1 Pulido, con razones en la
revisión): contraste con transparencia alta, teclado para lo que es solo clic derecho, una sola
fuente de nombres con su test, reducir movimiento en vivo, atajos que faltan en Configuración ›
Atajos, ACL de la carpeta de datos movida, pipe con DACL y plazo, límites de conexiones de «En tu
casa»; la pasada manual con Narrador/NVDA (C600); `cargo deny`, SignPath (D11) y la clave (D12)
siguen como estaban.

**Hecho, B13 capturas (2026-11-13, rama de agente; QA C610–C616).** `dev` verde con B3, la
revisión β y MusicBrainz/LRCLIB juntos (cargo, pytest 654, smoke nativo 208, `install-test.ps1`);
C116 mide la CPU del mini quieto como mediana de 6 × 10 s (C610). `packaging/b13-shots.ps1` +
`tools/b13shots` (Go): 2–3 copias a la vez (nativas por la sonda, la web/Tauri por CDP con su
identificador propio), cada estado de cada área a 720/980/1280/1920, Sobrio/Vidrio/Cristal (la web
no tiene preajustes: su captura es Vidrio), español e inglés, y el mini; pares e `index.json` con
las cifras de compare.ps1 en `%TEMP%\bakin-b13`. **Falta de B13:** los revisores por área (a
Música/mini/reproductor, b Descargas/Convertir/hub, c Imágenes/Wallhaven/visor, d Configuración y
lo demás), arreglos con su QA y chequeo, y repetir hasta una pasada limpia; 100 %/150 % y vertical
todavía no están en la herramienta; el menú de la bandeja es de Windows (no se captura).

**Hecho, B13 (e) fidelidad del vidrio (2026-11-13, rama de agente; QA C710–C714;
`docs/research/2026-11-13-b13-glass.md`).** El «1:1» de α1 nunca comparó vidrio (fondo plano y
glass-midas sin su script); ahora `gui/reference/glass.ps1` pone glass-midas real y el kit sobre el
mismo escenario. El smoke no capaba nada en Vidrio (Cristal no se juzga por PrintWindow). Faltaba el
**borde de luz** del tier refract (hilo a 1,25 px, (n·L)² a −60°, blanco 0,2 sobre el fondo ×4),
la escarcha refract sin saturar, la sombra de Lite, la atenuación bajo el diálogo, y en **Sobrio**
los paneles flotantes seguían esmerilados. Todo en el kit (`components/glass.rs`): Vidrio pasa a
ser el tier refract (lo que WebView2 le daba a las tarjetas; sigue siendo la escarcha de Z2 + el
borde), las tarjetas anchas (radio 28) son lite como en la web. No se iguala: el bisel que dobla
el fondo (sin shaders), el borde del desenfoque por elemento y ver lo que se mueve detrás; ver la
nota. Diferencia del tablero en el escenario: 19,75 % → 8,59 % (Sobrio 26,94 % → 9,70 %).
**Compuerta β**: la revisión visual exhaustiva (B13) con una pasada limpia; todos los presupuestos de §2 y PLAN §5 en verde en release; smoke nativo
completo (los 75 checks de hoy + los nuevos de §12) en verde en la PC del usuario; pytest del
`bakin-catalog` y `cargo test` del workspace en verde; checklist de paridad (§6) sin casillas
vacías o con decisión escrita; `docs/QA.md` sin «→ A» evitables; Defender limpio; instalador
firmado (minisign y, si D11 = sí, Authenticode).

---

### 5.10 1.0.0 «Publicación»

1. **D14: OK explícito del usuario** para publicar y para pushear al repo público.
2. `release.ps1 -Publish` desde **pwsh** (HANDOFF › Cómo seguir, actualizado en B11); release en
   borrador → publicación a mano; `latest.json`; página de descarga (`bakin-releases`) sin tocar.
3. `export-public.ps1` → clon `%TEMP%\bakin-public` → push con el OK.
4. HANDOFF: «1.0.0 publicada»; la prueba a mano del usuario viene **después** (decisión 2); lo
   que encuentre va a `docs/PLAN.md` §7 y sale en 1.0.x.

---

## 6. Paridad por pantalla (la checklist)

Regla: **cuando una pantalla pasa a GPUI, sus checks pasan al cliente `native` el mismo día, con
el mismo nombre y número**, y los checks web de esa pantalla se borran (TEST §5). Cada fila se
tilda cuando la sección de PAR está entera en la pantalla nueva (los textos, los estados
recordados 💾, las confirmaciones, el deshacer, las preguntas de una sola vez, lo angosto).

| Pantalla / área | Secciones de PAR | Fase | Checks que migran | Nuevo |
|---|---|---|---|---|
| Modo mínimo | §11, §21 «Mini», §28.23–24 | α2 | C36, C41, C60, C61, C67, C68, C77, C107 | C116 |
| Bandeja | §23, §1 «Reapertura», «Salida» | α2/β | C9, C10, C43 (sin motor), R1, R13, R14 | — |
| Ventana y chrome | §1, §27.9 (anchos), §27.8 (vidrio) | α4 (U2), β (B1) | C34, C39, C74, C76, C78, C105 | C124 |
| Barra superior | §2 | α4 (U2) | C33, C74, C92, C111 | — |
| Fondo de la ventana | §3 | α4 (U3) | C37 | — |
| Barra lateral | §4 | α4 (U4), α7 (P4) | C31, C32, C76 | — |
| Lista y estados vacíos | §5.1–§5.4, §28.4–5 | α4 (U5) | C5, C21, C38, C69, C81, C82, C112 | C117 |
| Eliminadas | §5.5 | α3 (I4) | C26, C111 | — |
| Acciones de ítem | §5.6, §28.6 | α4 (U10) | C13 | — |
| Música: vistas | §7.1 | α4 (U6) | C8, C28, C86, C87, C88, C99 | C118 |
| Música: lista | §7.2 | α4 (U5) | C73, C109, C110, C111 | — |
| Música: acciones y menús | §7.3, §7.4, §7.5 | α4 (U7) | C6, C35, C111 | — |
| Playlists | §7.6 | α4 (U10) | C15, C16, C98, R24 | — |
| Arreglar la biblioteca | §7.7 | α4 (U10), β parte 7 (MusicBrainz ✅) | C84, C85, C89 | C560–C564, C568 |
| Selección | §8, §28.13 | α4 (U7) | C30, C58, C110 | — |
| Reproductor | §9, §9.1, §28.1–2 | α4 (U8) | C17, C20, C23, C24, C29, C59, C94, R26 | — |
| Letra | §10 | α4 (U9), β parte 7 (LRCLIB ✅) | C94, C111 | C565, C566, C569 |
| Descargar: hub | §12, §12.1–§12.6, §28.17–19 | α6 (D5) | C4, C33, C40, C42, C47, C49, C52, C53, C64, C90, C91, C97, C113 | C121 |
| Descargas | §13, §28.28–29 | α6 (D4) | C12, C51, C54, C92, C106, C108, C112 | C119 |
| Convertir | §14, §22 | α6 (D6) | C14 | — |
| Imágenes: tiles y filtros | §4.2, §4.4, §4.5, §5.2, §6.1, §6.5, §28.3, §28.14 | α7 (P4) | C21, C25, C46, C57, C66 | C122 |
| Visor | §6.2 | α7 (P5) | C22 | — |
| Fondos | §6.3, §6.4, §28.15 | α7 (P6) | C44, C45, C48, C55, C62, R28 | — |
| Configuración | §15 (todas las secciones) | α7 (P7, P8) | C3, C27, C63, C72, C79, C83, C93, C95, C100, C101, C104, C111, C112, R30, R31, R32 | C123, C420–C425 (respaldo ✅) |
| Apariencia | PLAN H.1 | α7 (P8, P9) | — | C123, C124 (refracción), R38 |
| Diálogos y menús | §16, §17, §0 «Diálogos» | cada pantalla | C56, C80, C111 | — |
| Toasts | §18, §28.9–10 | cada pantalla | C53, C80, C92 | — |
| Novedades, actualización, primer arranque | §19 | α7 (P10), β (B7) | C19, C102, R25 | — |
| Eventos del motor | §20 | α5/α6 | C106 | — |
| Atajos | §21, §15 «Atajos» | α4, α7 | C63, C75 | — |
| Enlaces desde afuera | §24 | α6 (D7) | R15, C64 | — |
| Página del teléfono y servidor | §25 | sin cambios (α3 I6, α5 Q5); servidor en `bakin-core::lan` y nativo ✅ (β parte 3) | C100, C101, C114, R31 | C430–C436 |
| SMTC | §26 | sin cambios | R5 | — |
| Transversales | §27.1–§27.7 | β (B6) | C103, C104, C105 | C125 |
| Estado persistido | §27.10 | α1 (A12) | C20, C111 | — |
| «Fácil de olvidar» | §28 (40 puntos) | β: se repasa uno por uno antes de cerrar | — | — |

Dos huecos que PAR no cubre y GPUI no trae: **video** (`<video>` en tiles y visor → P4/P5 y
**D8**) y **texto estático seleccionable** (no hace falta salvo en campos: GPUI «Selección»).

---

## 7. Seguridad: dónde cae cada arreglo

| Prioridad (SEC §12) | Arreglo | Fase / ítem |
|---|---|---|
| 1 (media) | Código LAN de 12; aviso «El teléfono mandó un enlace» (✅ previa P4, C114); `s` nuevo por request en la PWA; texto «red propia; cualquiera con la Wi-Fi y el código» | pendiente: α7 P7 «En tu casa»; TLS con huella en el QR → 1.x |
| 2 (media) | Respaldo: vista previa con nombres, ajustes nunca importados, presets con cookies apagadas, plantilla sin salir de la carpeta (✅ previa P5, C114) | se porta tal cual en α7 P3 |
| 3 (media) | Hashes de Python, `pip-audit`/`cargo audit`/`cargo deny`, acciones por SHA, required reviewers, clave del updater documentada y rotación | α1 A10; β B5, B7 (D12) |
| 4 (media) | SECURITY.md al día + aviso de privacidad del primer arranque | previa P7; α7 P10 |
| 5 (baja) | Redactor con cookies de Google y código LAN; `redact` en `media_raw`/`error`; `clean_preset` sin `..` (✅ previa, C114); test de nombres hostiles con el yt-dlp real + `--windows-filenames` + guarda de `..`/dispositivos (✅ C137: encontró que una playlist «..» subía una carpeta); tope de 500 MB por miembro al extraer herramientas (✅ C136); `wallpaper_set`/`lockscreen_set` solo dentro del asset scope (✅ C140); `read_text_file` solo con diálogo del shell o en Descargas/Documentos/Escritorio, `.m3u8` solo, cookies.txt ≤ 2 MB y de texto (✅ C138) | hecho en 0.25 (2026-11-07); se portan en α6 D1, D2, D8; α7 P6 |
| 6 (con 1.0) | Captura del escritorio como contrato con test | α7 P9 |
| 7 (con 1.0) | SignPath | β B5 (D11) |
| 8 (con 1.0) | Invariantes de rutas portadas con tests; panic aislado del decodificador (✅ R39: `panic = "unwind"` + `catch_unwind` alrededor del decodificador, cualquier otro panic sigue abortando. **Costo medido**: `bakin-desktop.exe` release pasa de 9,26 MB (abort) a 14,92 MB (unwind), +5,66 MB / +61 % (tablas y landing pads de todo Tauri/tokio/axum), 2026-11-07. Decide el usuario: si no vale, volver a `panic = "abort"` en `Cargo.toml` es una línea y el resto del código sigue igual (sin atrapar); en la 1.0 GPUI conviene medirlo de nuevo o aislar el decodificador en un proceso aparte); `cargo deny` antes de gpui | α3 I1, α6 D1, β B5; A10 |
| 14b (después → hecho) | Comandos de la ventana mini restringidos a los que usa `mini.js` y comentario de capabilities corregido | ✅ C139 (2026-11-07) |
| 9 (con 1.0) | Asset scope y `img-src` | **se cae solo** sin WebView (SEC §12.9) |
| 10–14 (después) | TLS LAN, ACL al mover datos, UA de Spotify, Dependabot `glib`, `pre-push` | 1.x salvo `pre-push` (β B5, cuesta nada) |

Lo que **se conserva tal cual** (SEC §13): lista blanca de métodos del motor (ahora la llama el
shell directo), `bakin://` y portapapeles con confirmación, servidor solo en IPs privadas con
comparación constante y rate limit, bóveda DPAPI con copia efímera + wipe + sweep, redactor,
allowlist del respaldo, Papelera obligatoria, tags con backup y deshacer, updater firmado sin
instalación automática, `Cargo.lock` + `--locked`, bootloader propio con hash, release en
borrador, export público que falla si se filtra una ruta real o el e-mail.

---

## 8. Pruebas: las tres capas y las reglas

* **Capa 1** (`cargo test -p bakin-ui`, `#[gpui::test]`, `TestAppContext`/`VisualTestContext`;
  TEST §3.1): estado y transiciones, acciones y atajos, foco y Tab, `simulate_resize` a
  1280/980/720 con `debug_bounds` (nada fuera del viewport, ≥ 24 px), diálogos, determinismo con
  `iterations = 50` donde hay carreras. Cada pantalla recibe un `trait EngineClient` (`FakeEngine`
  con los JSON de `BAKIN_FAKE_*`) y un reloj inyectado. **No** prueba texto cortado (fuentes Noop),
  colores, vidrio ni rendimiento.
* **Capa 2** (la sonda, A5 ✅; TEST §3.2): el `ui-smoke.mjs` de hoy con cliente `native`
  (`ui-smoke.ps1 -Native` o `BAKIN_NATIVE=1`; exe con `--features probe` en el perfil `smoke`, nunca
  en `target\release`); mismos nombres y números; «sin errores de JavaScript» → «sin pánicos ni
  errores» (`problems[]` del panic hook y de los `error!` del log); presupuestos con el mismo
  PowerShell + `/metrics` (`native_max` donde lo hay); **C103 sin axe**: reglas propias (nombres,
  Tab, un modal, Esc, contraste por tokens, reduce-motion); **C105**: ningún nodo visible con
  `bounds.right > viewport.width`, `clipped` por `shape_line`, `min(w,h) < 24`. Hoy cubre la ventana
  principal y la galería (C175–C177); cada pantalla que pase a GPUI trae sus checks el mismo día.
  Clics por `/invoke` (dentro de GPUI) o `/mouse` (mensajes a nuestro HWND); el tamaño por el
  `/resize` de la sonda, nunca `Window::resize` (activa la ventana).
* **Capa 3** (TEST §3.3): `/screenshot` por `PrintWindow(PW_RENDERFULLCONTENT)` (probado: da imagen
  con y sin DComp, tapada y al fondo; con flags 0, negro); datos de muestra, `BAKIN_FAKE_CLOCK`,
  `BAKIN_NO_ANIM=1`, 100 %, fuente embebida, vidrio sólido; ΔE ≤ 16 y ≤ 0,5 % de píxeles; pocas
  (mini ×3, barra del reproductor, un diálogo); `warn_only` en CI con WARP.
* **Reglas**: nada toca mouse/teclado/foco del usuario (A6, R40); `PostMessage` solo para
  hit-test, drags en capa 1; la sonda nunca en release (A5); capturas solo con imágenes generadas;
  ningún smoke ni ventana mientras el usuario juega; medir en release.
* **CI** (TEST §6): capa 1 en el job `test`; `smoke-native` experimental; el smoke completo sigue
  siendo local en `release.ps1`.

---

## 9. Mejor NO hacerlo (no-objetivos de la 1.0)

De OPT «Parte 2» (X1–X30), de GPUI, REF y SEC, y de las decisiones del usuario:

| # | La tentación | Por qué no | Alternativa |
|---|---|---|---|
| X1 | Enganchar DWM (OpenFluidGlass) | API no documentada, GPL, se rompe en silencio | B1/B3, capa (c) |
| X2 | Shaders compilados en tiempo de ejecución por combinación de controles | trabas, dxc/fxc, caché | constant buffer (B6) |
| X3 | Fork de gpui «para tenerlo bajo control» (grande **o chico**, en la 1.0) | deuda permanente; cada rebase cuesta días | `gpui-pre` fijado; `[patch]` listo pero vacío; contribuir upstream en 1.x si hace falta |
| X4 | Refractar el escritorio prendido por defecto, 60 fps, resolución completa, o WGC sin borde | GPU continua; consentimiento MSIX; privacidad | P9 |
| X5 | Bajar la prioridad de todo Bakin | el audio se corta | F3 solo hijos; audio alto |
| X6 | `EmptyWorkingSet` | cosmético | achicar de verdad (A1, A2) |
| X7 | WASAPI exclusivo / bit-perfect | roba el dispositivo a Discord y al juego | D1–D3 |
| X8 | Anillo de audio de pocos ms | más cortes | nada |
| X9 | Pre-generar miniaturas o escanear con todos los núcleos al arrancar | CPU a fondo jugando | a demanda, 2 hilos |
| X10 | Recodificar o convertir la biblioteca a WebP/AVIF | toca archivos del usuario | miniaturas propias |
| X11 | yt-dlp como módulo dentro del motor | se rompe cada semana | proceso propio (D1) |
| X12 | Acelerar YouTube | 429, «no eres un bot» | regla de la casa |
| X13 | Prefetch de Wallhaven / caché agresiva | Cloudflare | I1 + I2 |
| X14 | Transcodificar para el celular | CPU jugando | J1–J3 |
| X15 | PyInstaller onefile, UPX | 3–4 s en frío; falsos positivos | onedir |
| X16 | MSIX | cambia instalación, firma, sandbox | Consumo |
| X17 | Actualizaciones diferenciales | infra para ~10 MB | instalador chico |
| X18 | `target-cpu=native`, PGO | se cae en otra PC | A10 |
| X19 | Detectar juegos sondeando procesos o con inyección | anticheat | C1 |
| X20 | Motor siempre despierto | 28–50 MB para siempre | F1 + bakin-catalog |
| X21 | Precargar portadas de toda la cola | memoria invisible | LRU + prefetch |
| X22 | Todo el shell async con tokio | el reproductor es un hilo dedicado | dejar los hilos |
| X23 | Motor de texto propio | se pierden ClearType y fallback | DirectWrite |
| X24 | Atlas de portadas en disco (DDS) | prematuro | — |
| X25 | SQLite para settings/hotkeys/mini | archivos de 100 bytes | JSON |
| X26 | Otro motor web para YouTube Music/Wallhaven | decenas de MB | I2 |
| X27 | Flags de WebView2 durante la transición | la WebView se va igual | nada |
| X28 | Mini dibujado por CPU para bajar a 10 MB | dos UIs | C2 |
| X29 | `notify` sobre red o USB | poco fiable | solo unidades fijas |
| X30 | Apagar el hilo VSync o parchear `Present` | rompe el ritmo | A5 |
| X31 | WebView2 como HWND hijo dentro de GPUI («pantalla a pantalla en una sola ventana») | apaga DComp, tapa todo, foco e IME a mano (GPUI «Convivir con Tauri») | binario nuevo, pantalla a pantalla como orden de trabajo |
| X32 | Tauri + GPUI en el mismo proceso | dos loops, dos manifiestos, dos `windows` | binario nuevo |
| X33 | Enviar un híbrido o publicar la 0.14–0.24 | decisión del usuario | 1.0 entera |
| X34 | Cliente InnerTube propio en Rust o `rustypipe` (GPL-3) dentro del shell | frágil / licencia | `bakin-catalog` en Python (D15 al final, si hace falta) |
| X35 | Temas de terceros con shaders | ejecución en GPU con datos ajenos (SEC §11) | tokens y preajustes propios |
| X36 | Linux/macOS, modelos locales (fase G), app nativa de celular, TLS LAN, gestor de descargas general | 1.x | — |

---

## 10. Riesgos y mitigaciones

| Riesgo | Qué puede pasar | Mitigación |
|---|---|---|
| **Shaders propios no existen en GPUI** (GPUI «Bloqueantes» 1) | el vidrio con refracción no se ve como el de hoy | Z2 lo decide antes de escribir una línea de producto; si (b) se ve pobre, H.1 se achica a acrílico + frost y se dice |
| **Memoria con imágenes** (GPUI «Bloqueantes» 2) | una grilla de wallpapers rompe los 100 MB | LRU + miniaturas al tamaño (A7), Z6 lo mide, `window_open_mb` duro |
| **`gpui-pre` es de un tercero** y cambia cada ~2 semanas (GPUI «Estabilidad»); RYP §2 desaconsejaba snapshots de terceros | API rota al subir; proyecto abandonado | fijado con `=`; subir a propósito con el OK (B7); `[patch.crates-io]` listo; si longbridge deja de publicar, `gpui 0.2.2`/upstream con lo que se pierde anotado |
| **Acrílico de DWM en Win10** (arrastre trabado, blur que no aplica, texto borroso) | Vidrio se ve mal en algunas PCs | Z2 en la PC del usuario; R43: fallback automático a Sobrio si `SetWindowCompositionAttribute` falla; Sobrio siempre disponible |
| **Click-through sobre DComp** no documentado | el modo gaming del mini no deja pasar clics | Z4 (subclass → `WS_EX_TRANSPARENT` → ventana aparte) |
| **Sin GPU / RDP / VM** | la app no abre | Z8 + R36: aviso y requisito documentado como Zed |
| **Accesibilidad** joven o apagada | regresión frente a WebView2 | D10 + reglas propias + Narrador a mano + límite conocido en Novedades |
| **Paridad de datos** (ids, tags, mixes) | biblioteca «distinta» al cambiar | tests cruzados; script de solo lectura sobre la biblioteca real (A3); un dueño por archivo (R41); respaldo antes de D6 |
| **Dos escritores** durante un flag | un lado pisa al otro | regla 2 de §0; smoke con el flag en los dos valores (R41) |
| **520 tests de Python** que se mudan | agujeros al portar | portar los tests **antes** que el código; contarlos en HANDOFF por fase |
| **yt-dlp**: árbol huérfano, cookies en claro, errores no reconocidos | — | Job Object; wipe + sweep; fixtures reales de salida; test de nombres hostiles |
| **`panic = "abort"`** con archivo malformado | un tema tira toda la app con el servidor y la cola | R39 en β B5 (decidir unwind en hilo o «saltar tema» antes de β) |
| **Captura del escritorio** sin indicador | privacidad; anticheats | contrato con test (P9), apagado por defecto, se apaga en actualización mayor, SECURITY.md |
| **Tamaño y arranque del shell** con `lofty`, `reqwest`, `zip`, `image` | exe grande | perfil por paquete (A1), `cargo bloat` (B8), `rusqlite` solo si D5 lo pide |
| **Defender** con un binario Rust nuevo con red y procesos hijos | falso positivo | `MpCmdRun` en `release.ps1`; SignPath (D11) |
| **Tiempo**: el PLAN lo llamaba L+ (meses) | se demora | fases con entregas que ya sirven (mini liviano, biblioteca sin motor, bandeja sin motor); nada se publica a medias; cada compuerta puede achicar (refracción, video, a11y) sin frenar |
| **Tests que «pasan» con texto cortado** (NoopTextSystem) | — | `clipped` solo en capa 2; anchos en las dos |
| **Goldens frágiles** | ruido | pocos, vidrio sólido, tolerancia, `warn_only` en CI |
| **La sonda se cuela en release** | superficie de ataque local | feature no default + `cfg` + verificación del exe + test del instalador |
| **`activate_window` roba el foco jugando** (TEST §8) | Alt inyectado en el juego | `bring_to_front()` único con guardia (A6, R40) |
| **El usuario pierde preferencias del `localStorage`** al pasar a la 1.0 | molestia | A12: exportar desde la app actual si hay tiempo; si no, decirlo en Novedades |

---

## 11. Lo que decide el usuario, y cuándo

> **Cambio del 2026-11-11 (el usuario):** «hasta que no esté la 1.0 terminada (1:1 la app nativa
> con la de Tauri) no puedo probar las cosas». Las pruebas del usuario (D4 mini a la vista, D6 la
> semana de Música, Z3 PresentMon, D1 el preajuste por defecto) **no frenan ninguna fase**: pasan
> a una **prueba integral al final**, después de B13 (la revisión exhaustiva con capturas) y antes
> de 1.0.0. Hasta entonces cada fase se cierra con lo automático (tests, smokes web y nativo,
> comparaciones lado a lado) y sus compuertas «del usuario» quedan anotadas para esa prueba.

| # | Decisión | Cuándo | Con qué en la mano |
|---|---|---|---|
| **D1** | **Preajuste por defecto: Sobrio (opaco) o Vidrio (desenfocado por Windows)** | al cerrar α0 | Z2 (GPU/CPU por modo) + Z3 (PresentMon con su juego) + capturas comparadas |
| D2 | Aceptar `gpui-pre` fijado (o volver a `gpui 0.2.2`) y si la capa (c) sigue en la 1.0 | al cerrar α0 | Z1, Z2, Z9 |
| D3 | Qué juego y cuándo corre el protocolo PresentMon (lo corre él) | α0, de nuevo en α5 y β | protocolo escrito (R45) |
| D4 | Aprobar el mini nativo a la vista | al cerrar α2 | la copia aparte con sonido |
| D5 | (técnica, se informa) SQLite o caché binaria para el índice | α3 I1 | medición con 3500 |
| **D6** | **Usar la pantalla Música una semana con su música real** y aprobarla | al cerrar α4 | binario nuevo como su Bakin de esa semana, respaldo previo |
| D7 | Si existe «Límite de velocidad en modo juego» (opción apagada) | α5 Q4 | — |
| **D8** | **Video en el visor**: «Abrir con…» + fotograma (1.0) o reproducir dentro con Media Foundation (L) | α7 P5 | costo |
| **D9** | **«Refractar el escritorio»** entra en la 1.0 o cae a 1.0.x | α7 P9, según Z2 | GPU/CPU quieto y con juego |
| D10 | Accesibilidad: AccessKit (si no paniquea) o `inaccessible()` + límite conocido | β B6 | prueba con Narrador/NVDA |
| D11 | **SignPath** (Authenticode) con la 1.0: pedir la cuenta OSS (proyecto público) | empezar en α6 (tarda); cierra en β | SEC §12.7, PLAN §6.11 |
| D12 | Dónde está la copia de la clave del updater y si se planea rotación | β B5 | H.5 |
| D13 | Dónde vive `glass-midas-gpui` (crate en el repo de glass-midas, consumido por tag de git fijado; publicado a crates.io con el OK) | α1 A4 | memoria «glass-midas» |
| **D14** | **OK de publicar la 1.0.0 y de pushear al repo público** | 1.0.0 | compuerta β cerrada |
| D15 | Si `ytmusicapi` muere: sidecar Rust `rustypipe` (GPL-3, proceso aparte) o quitar el catálogo | solo si pasa | RYP §9 |
| D16 | Textos finales de Apariencia (nombres «Sobrio / Vidrio / Cristal / Personalizado» y el del interruptor de captura) | α7 P8 | capturas |
| D17 | **Cuenta de Spotify** (pedido del usuario, 2026-11-07, por las playlists privadas, «Tus me gusta» y las de más de 100 temas). La API ya no deja una app para todos: desde feb-2026 el modo desarrollador admite **5 usuarios con Premium** por Client ID y el modo extendido pide una empresa con 250.000 usuarios activos por mes ([Spotify](https://developer.spotify.com/blog/2026-02-06-update-on-developer-access-and-platform-security)). Caminos: (a) «trae tu Client ID»: cada uno crea su app en developer.spotify.com y la pega en Configuración › Cuentas; login en el navegador con PKCE, solo el token en la bóveda, nunca contraseñas; (b) seguir con el enlace público (hasta 100 temas) + el CSV de Exportify (ya está), explicado mejor en el diálogo; (c) las dos. Recomendación: (b) ya y (a) como opcional | cuando el usuario lo pida (puede ir antes de la 1.0: no depende de GPUI) | — |
| D18 | **«Al salir de Bakin» cuando la versión nueva es solo instalador.** ✅ **Decidido (2026-12-07, el usuario lo dejó a criterio): el interruptor se queda**, porque el instalador también puede correr al salir; la C398 del smoke lo sigue usando | cerrada | `docs/research/2026-11-14-b13-final-config.md` Q1 |
| D19 | **Ícono propio del usuario** (Inkscape, `assets/brand/`). ✅ **Decidido (2026-12-07): de 48 px para arriba su «Bak» (Oscuro) sobre la placa clara redondeada (#FAF6FF → #E2D6FA, radio 22 %, margen 12 %); 16–40 px solo su «B» (78 % del alto) en la misma placa.** Generado por `tools/geniconset` (QA C891–C893) | cerrada | la maqueta del coordinador |

---

## 12. Números de QA reservados

Continúan después de los que ya tomó la previa: **C114** (seguridad barata: código LAN de 12,
aviso del enlace del celular, vista previa del respaldo + ajustes nunca importados + presets con
cookies apagadas, plantilla que no sale de la carpeta, cookies de Google redactadas, SECURITY.md)
y **C115** (anillo de audio lock-free + prioridad del decodificador + cola escrita solo al cambiar
en otro hilo + test de voseo). Este plan empieza en **C116** y **R36**. Tomados fuera de orden
(2026-11-07): **C120** (modo juego, primera parte en el shell Tauri) y, después de C130 (el del núcleo), **C133**
(Job objects: sin huérfanos), **C134** (nada de red al arrancar: OPT F8, I4) y **C135** (cadena de
suministro, A10); después de C141 (A9), **C142** (A7 miniaturas), **C143** (A8 medición) y
**C144** (A12 `ui-state.json`); **C175–C177** (A5: la sonda y el smoke nativo). Cada fila se agrega a
`docs/QA.md` cuando su ítem se hace, en inglés como las demás. **C350–C389**: β B2/B7 (bandeja,
atajos, autoarranque, updater; usados C350–C366, 2026-11-11). **C420–C449**: β parte 3 (respaldo, «En tu casa», release del zip nativo; usados C420–C425, C430–C436, C440). **C485–C509**: β parte 4 (instalador nativo, clic en avisos, logs del shell; usados C485–C499). **C530–C559**: β parte 6, B3 (el cambio de mando; usados C530–C540). **C560–C579**: β parte 7 (MusicBrainz y LRCLIB nativos; usados C560–C570). **C580–C609**: revisión β de seguridad y accesibilidad (B5/B6; usados C580–C600). **C890–C899**: el ícono propio del usuario (D19) y dos arreglos de Música del lado a lado con su biblioteca (2026-12-07; usados C890–C894).

| # | Fase | Qué | Cómo |
|---|---|---|---|
| C116 | α2 | Modo mínimo nativo: bar/card/info, ⋯ con sus ítems y orden, siempre encima, modo gaming con la pregunta de una vez y click-through, rueda = volumen, posición recordada, letras en tarjeta; sin `msedgewebview2`; ≤ 45 MB, < 250 ms, 0 % CPU | capa 1 + sonda + 3 goldens |
| C117 | α3 | Biblioteca en Rust: abre sin motor, incremental, Papelera/restaurar (`BAKIN_FAKE_BIN`), 3500 < 1 s, abrir desde la bandeja < 300 ms, `tray_music_mb ≤ 20` | cargo test `core::index::*` + smoke con `BAKIN_LIB=rust` |
| C118 | α4 | Música nativa: lista de 5000 a p95 ≤ 8 ms, columnas, selección, menús, reproductor, cola arrastrable, letra, playlists, arreglar; ≤ 100 MB y < 1 s con 5200 temas | capa 1 (`iterations`) + sonda + `/metrics` |
| C119 | α5 | Cola y programador en Rust: `queue.json` de Python la retoma Rust y al revés; motor stateless por trabajo; bandeja con descargas ≤ 100 MB entre trabajos; horarios, límite, 429, seguidos | cargo test `core::scheduler::*` + smoke C12 con `BAKIN_FAKE_ENGINE=1` |
| C120 | α5 | Modo juego automático: con un juego al frente Bakin pasa a Sobrio, sin animaciones, mini a 1 Hz, hijos a prioridad baja, captura apagada, sin chequeos; ícono en bandeja; vuelve al salir | cargo test (`gamemode` con foreground simulado) + sonda (`/state.game_mode`) + M (PresentMon) |
| C121 | α6 | Descargas, Convertir y el hub nativos; yt-dlp en Job Object (cancelar mata el árbol, también si Bakin muere); nombres de archivo hostiles no salen de la carpeta | cargo test + descarga real en la copia + smoke |
| C122 | α7 | Imágenes nativa: grilla, filtros (29 colores), visor, menú de fondo por monitor, encuadre, «Fondo N», tiles de video con fotograma | capa 1 + sonda (`BAKIN_DRY_WALLPAPER=1`) |
| C123 | α7 | Configuración nativa entera + Apariencia: Sobrio/Vidrio/Cristal + «Personalizado», cambio en caliente (opaca pide reabrir), modo juego fuerza Sobrio; `lan` con error se muestra | capa 1 + sonda («cada ajuste en un solo lugar») |
| C124 | α7 | Refractar el escritorio: apagado por defecto, texto exacto, se suelta oculta/bandeja/bloqueo/UAC/tapada, nunca a CPU (CI), smoke con el interruptor apagado, la capa de fondo excluida de la captura y la interfaz visible en OBS | cargo test + grep en CI + M |
| C125 | β | Accesibilidad nativa: Tab recorre todo lo visible, cada interactivo con nombre, un modal a la vez y Esc, reduce-motion sin deslizamientos; Narrador lee (si D10 = AccessKit) | sonda (reglas sobre `/tree`) + M (Narrador, FastPass) |
| C126 | β | Arranque de la 1.0: `first_frame_ms ≤ 500`, ≤ 100 MB, sin red ni motor al arrancar, `--background` sin ventana ni renderer; `ui-state.json` con la última vista | `measure.json` + smoke |
| C127 | β | Sistema sin Tauri: bandeja, instancia única (segunda instancia abre y entrega `bakin://`), atajos globales (nunca en copias), autoarranque, notificación con AUMID, updater propio (descarga en segundo plano, instala al cerrar, nunca con descarga en curso) | cargo test + smoke + H.3 |
| R36 | α0/β | Sin GPU (adaptador básico/WARP), en VM o por RDP: Bakin abre con aviso «sin aceleración» y efectos bajos; si no puede, dice el requisito | M (anotado en Budgets) |
| R37 | β | Device lost (driver que se cae, suspensión): la ventana se recrea sin perder cola ni vista | M |
| R38 | α7 | La captura pierde acceso (UAC, bloqueo, RDP, pantalla completa exclusiva): vidrio sin refracción, reintento a los 2 s, nunca en bucle ni error visible | cargo test (simulado) + M |
| R39 | β | Un archivo de audio malformado no tira la app: se salta el tema y se avisa | cargo test con fixture corrupto |
| R40 | α1 | Abrir Bakin desde la bandeja, el atajo o una segunda instancia es lo único que trae la ventana al frente; con `BAKIN_HOME` nunca; ninguna prueba inyecta teclas ni mueve el mouse | cargo test (uso único de `activate_window`) + revisión del smoke |
| R41 | α3/α5 | Con `BAKIN_LIB`/`BAKIN_QUEUE` en cualquier valor, cada archivo tiene un solo escritor; el smoke pasa en los dos | smoke ×2 + test de dueños |
| R42 | α1 | Un archivo que `lofty` no lee (WMA, MP3 raro) se lista sin título; nunca cae al motor | cargo test + script sobre la biblioteca real |
| R43 | α0/α7 | Win10 con acrílico que traba el arrastre o no aplica: Bakin cae a Sobrio solo y lo dice en Apariencia | M + cargo test del fallback |
| R44 | α0/α4 | Dos monitores a 100 % y 150 %: la ventana y el mini se ven nítidos al cruzar; el visor y el encuadre respetan la escala | M |
| R45 | α0/α5/β | Protocolo PresentMon: sin Bakin / bandeja sonando / mini arriba (translúcido y opaco) / ventana en cada preajuste; el juego no pierde fps ni Independent Flip con Sobrio y mini opaco | M (planilla en Budgets) |
| C130 | α1 | Paridad Rust ↔ Python: carpeta de datos, ids, migraciones y `.bakin-meta.json` idénticos (agregado al hacer A2; C128/C129 los tomaron arreglos de la 0.24) | cargo test `-p bakin-core` + `test_core_parity.py` |

---

## 13. Qué cambia en `docs/PLAN.md` y dónde sigue

* PLAN §4 › 1.0 es ahora un resumen que apunta acá; H.1 se conserva allá en su forma corta.
* H.3–H.6 viven en β B5–B7 de este archivo.
* 0.19.1 y 0.19.2 de PLAN se hacen como α3 y α5; 0.19.3 (Wallhaven) como α7 P1.
* 0.17.3 (mini nativo) se cierra con α2; su C58 queda reemplazado por C116.
* `docs/HANDOFF.md` › «Cómo seguir» se reescribe en β B11 (release sin Tauri).
