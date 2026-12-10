# Paso cero 1.0 — Z6 (lista) y Z10 (presupuestos): resultados

Prototipo descartable (PLAN-1.0 §5.1). `gpui-pre =0.3.11` + `gpui-pre-platform`, sin gpui-kit.
Medido el 2026-11-07 en la PC del usuario (Windows 11, AMD Radeon RX 9060 XT, monitor de 144 Hz,
**100 % de escala**, DPI 96), build release, ventana de 1000×680 lógicos sin foco y al fondo del
orden Z. Solo portadas sintéticas (600 JPEG de 640×640 con degradés y círculos, generados por
`gen`); ninguna portada, foto ni música reales.

## Qué hay

- `src/main.rs`: la ventana con la lista de Música como hoy (`rowFor`/`.lib-row`: portada de
  36 px con esquinas redondeadas, título + segunda línea en 1 de cada 4 filas → **alto variable**
  44/52 px, artista, álbum, agregado, duración, formato), 5000 filas con `list()` +
  `ListState::with_uniform_item_height` (estimado; se mide perezosamente). Vista de grilla de fotos
  (`view=grid`): mosaicos 16:9 de 224×126, 4 por fila, 3000 fotos. El recorrido es por código
  (`ListState::scroll_by(80 px)` por cuadro, hasta el final y de vuelta), sin mouse.
- `src/cache.rs`: `LruImageCache`, un `ImageCache` de GPUI con tope en bytes. Las fuentes son
  `bk://<portada>/<w>x<h>` en **píxeles físicos** (`tamaño lógico × scale_factor`); un pool de
  **2 hilos** (prioridad baja) decodifica el original y lo reduce con `fast_image_resize`; LIFO
  (lo que está en pantalla primero) y **cancelación**: un trabajo que ninguna fila pidió en los
  últimos 2 cuadros se descarta sin empezar. Desaloja por LRU solo lo que no se dibujó en el cuadro
  anterior, con `cx.drop_image` (saca la imagen del atlas DirectX).
- Comparación: `RetainAllImageCache` de GPUI leyendo miniaturas ya hechas en disco del mismo
  tamaño (`retain`), y el caso ingenuo `img(ruta)` del original de 640 px (`retain-full`).
- `src/measure.rs`: working set privado (lo que muestra el Administrador de tareas), commit,
  VRAM del proceso (DXGI `QueryVideoMemoryInfo`, coincide con PDH «GPU Process Memory»), CPU.
- `src/bin/capture.rs`: una captura de la ventana con Windows.Graphics.Capture (sirve con
  DirectComposition y con la ventana tapada). `run.ps1`: la matriz, y vigila cada 100 ms que la
  ventana no quede en primer plano.

## Números (release, 100 %)

Trabajo de CPU por cuadro = desde `render()` hasta el `paint` del último elemento. Intervalo =
entre cuadros (a 144 Hz el ideal es 6,94 ms). Memoria: privada / VRAM, en MB.

| Caso | 1.er cuadro | CPU/cuadro p50 / p95 | Intervalo p95 | Antes | Pico | Tras volver arriba (+3 s) |
|---|---|---|---|---|---|---|
| Lista, LRU 32 MB, miniatura 36 px | 115 ms | 0,78 / 1,22 ms | 7,27 ms | 20,7 / 21,8 | 27,2 / 31,8 | 25,7 / 31,8 |
| Lista, RetainAll, 36 px | 110 ms | 0,75 / 1,01 ms | 7,29 ms | 20,5 / 21,8 | 25,8 / 31,8 | 24,9 / 31,8 |
| Lista, LRU 32 MB, 96 px | 102 ms | 0,77 / 1,15 ms | 7,33 ms | 20,8 / 21,8 | 51,7 / 47,8 | 49,4 / 47,8 |
| Lista, RetainAll, 96 px | 102 ms | 0,75 / 1,00 ms | 7,32 ms | 20,8 / 21,8 | 49,2 / 47,8 | 48,2 / 47,8 |
| Lista, LRU **4 MB**, 96 px (fuerza desalojo) | 102 ms | 0,78 / 1,21 ms | 7,32 ms | 22,0 / 21,8 | 32,2 / 31,8 | 29,9 / 31,8 |
| Grilla 16:9, LRU 32 MB | 97 ms | 0,20 / 0,26 ms | 7,33 ms | 27,0 / 29,8 | 71,3 / 65,8 | 60,2 / 65,8 |
| Grilla 16:9, LRU 16 MB | 95 ms | 0,20 / 0,26 ms | 7,30 ms | 26,8 / 29,8 | 51,4 / 47,8 | 43,3 / 47,8 |
| Grilla 16:9, RetainAll | 97 ms | 0,14 / 0,22 ms | 7,28 ms | 28,7 / 26,8 | 96,5 / **103,8** | 95,3 / 103,8 |
| Lista, `img(ruta)` del original 640 px, solo 800 filas (100 portadas) | 100 ms | 0,75 / 1,15 ms | 7,30 ms | 31,6 / 29,8 | 197 / **432** (commit 635) | 193 / 432 |

- **Scroll**: en todos los casos un solo cuadro de ~5700 pasó de 1,5× el vsync; p99 del intervalo
  ≤ 7,6 ms. 5000 filas a 144 fps sin tirones; la CPU por cuadro es ~1 ms (p99 ≤ 1,4 ms).
- **Reposo**: 0 cuadros por minuto y 0–1 % de un núcleo en 20 s sin eventos (un caso dio 6/min:
  el mismo en el que Windows le dio el primer plano un momento, ver abajo).
- **La LRU**: con 32 MB la lista de 600 portadas a 36 px (3 MB en total) **nunca llega al tope**;
  a 96 px son 22 MB, tampoco. El desalojo se probó con 4 MB (1024 desalojos, quedó en 4,2 MB) y
  en la grilla (5406 desalojos con 32 MB, 5704 con 16 MB). Con 0 pendientes y 0 cancelados a
  80 px/cuadro: el pool de 2 hilos (1,2–1,5 ms por miniatura) alcanza para este ritmo.
- **Al salir de pantalla**: la RAM baja (grilla 71 → 60 MB con 32 MB; 51 → 43 con 16 MB;
  RetainAll queda en 95). La **VRAM no baja mientras la caché está viva**: queda en su marca
  máxima, acotada a ~2× el tope (66 MB con 32; 48 con 16; RetainAll 104 y sigue creciendo con la
  biblioteca). Motivo: el atlas DirectX de `gpui-pre` reserva texturas de 1024×1024 (4 MB) y solo
  libera una cuando **todas** sus miniaturas se fueron; el LRU deja texturas a medio usar.
- **Vaciar la caché sí devuelve todo**: `clear()` (lo que haría cerrar a la bandeja, OPT C7)
  llevó la grilla de 62 → 29 MB de RAM y de 68 → 32 MB de VRAM en 3 s (= el piso de la ventana).
- **El caso ingenuo** (`img(ruta)` del original): 100 portadas ya son 432 MB de VRAM y 635 de
  commit: cada 640×640 ocupa una textura de atlas propia de 4 MB. Confirma OPT A2.

## Lo que encontré de paso (sirve para Z1, Z4, Z9)

- **`show: false` y mostrarla nosotros (`SetWindowPos(SWP_SHOWWINDOW)`) deja la ventana negra**:
  GPUI dibuja (corre `render`, mide cuadros) pero nunca presenta, y la VRAM queda en 10 MB. La
  primera tanda de números (con ese modo) se tiró. Con `show: true, focus: false`
  (`SW_SHOWNOACTIVATE`) + `HWND_BOTTOM` enseguida, se ve bien. Para Z1 («`show: false` + mostrar
  tras el primer cuadro»): hay que mostrarla con la API de GPUI, no a mano.
- **Primer plano**: en 2 de 21 corridas `GetForegroundWindow` apuntó a la ventana de prueba
  durante 0,7–1,4 s, sin clic ni `activate_window` nuestro; las otras 19, nunca. No encontré la
  causa (¿la regla de Windows que le pasa el foco a la última ventana creada por el proceso
  lanzado desde la ventana en primer plano?). Z4 tiene que medirlo con el juego abierto antes de
  confiar en `focus: false`.
- **Rueda**: `WM_MOUSEWHEEL` posteado a la propia ventana (sin `SendInput`, sin mover el cursor)
  llega a GPUI y desplaza la lista (10 muescas → 13 filas). El touchpad (DirectManipulation) no se
  puede simular sin entrada real: **queda para que lo pruebe el usuario** a mano.
- **Capturas (Z9)**: `PrintWindow(PW_RENDERFULLCONTENT)` da **negro** sobre GPUI, también con
  `GPUI_DISABLE_DIRECT_COMPOSITION=1`. `Window::render_to_image` existe pero en Windows dice «not
  implemented for this platform». **Windows.Graphics.Capture sí funciona** (`capture.exe`), con la
  ventana tapada y sin borde amarillo.
- `default-features = false` saca `windows-manifest`; con 100 % no cambia nada, pero en la app
  real el manifiesto (DPI por monitor) tiene que estar.
- Alto variable: `with_uniform_item_height` es necesario; sin estimado, `scroll_by` saltaría filas
  todavía no medidas (alto 0).

## Compuertas

- **Z6 — ✅ (con una salvedad)**. 5000 filas de alto variable con portadas a 144 fps, CPU ~1 ms
  por cuadro, p95 del cuadro 7,3 ms (presupuesto `scroll_frame_p95_ms ≤ 8`). La LRU acota RAM y
  VRAM y devuelve la RAM al salir de pantalla; la **VRAM se devuelve solo al vaciar la caché**
  (salvedad: con la ventana abierta queda en ~2× el tope). No hace falta bajar a 64 px ni a 16 MB
  para la lista.
- **Z10 — ✅ para la parte de lista y memoria**. Ventana con 5000 temas y las 600 portadas
  recorridas: **~26 MB privados + ~32 MB de VRAM**, primer cuadro **95–115 ms** desde que arranca
  el proceso, 0 cuadros/min en reposo. Falta sumar el vidrio (Z2) y el mini vacío (otra parte de
  Z10), que no se midieron acá. Ojo: medido a 100 %; a 150 % las miniaturas pesan 2,25× (sigue
  dentro).

## Recomendaciones

1. **Miniatura de la lista = el tamaño al que se dibuja**: 36 lógicos × escala (36 px a 100 %,
   45 a 125 %, 54 a 150 %), no 96. A 96 la lista cuesta +24 MB de RAM y +16 MB de VRAM por
   nada. 96 lógicos solo donde se ve a 96 (grilla de álbumes); 320 para reproductor/SMTC (H1).
2. **Tope de la caché: 16 MB para la ventana** (una sola caché compartida por lista y grilla).
   La lista entera no llega a 4 MB; la grilla de fotos es la que lo usa. Con 16 MB la grilla queda
   en 51 MB privados / 48 MB VRAM de pico.
3. **Vaciar la caché al cerrar a la bandeja o minimizar** (OPT C7): es lo único que devuelve la
   VRAM del atlas.
4. Si la VRAM de la grilla importa más adelante: atlas por tamaño o desalojar por textura entera
   (parche a `gpui-pre-windows`); no hace falta para la 1.0.
5. Nunca `img(ruta)` de un original: siempre por el caché de miniaturas (A2); el pool de 2 hilos
   con prioridad baja y cancelación alcanza (0 huecos a 80 px/cuadro).

## Cómo repetirlo

```powershell
$env:CARGO_TARGET_DIR = "$env:USERPROFILE\.bakin-proto-target"
cargo build --release --manifest-path desktop/proto/list/Cargo.toml
$exe = "$env:CARGO_TARGET_DIR\release\bakin-proto-list.exe"
& $exe gen <carpeta> 600 36x36,96x96,224x126       # portadas sintéticas + miniaturas para `retain`
pwsh desktop/proto/list/run.ps1 -Covers <carpeta> -Out <carpeta-resultados>
```
