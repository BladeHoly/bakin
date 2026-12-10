# Z2 — Vidrio, tres modos (paso cero de la 1.0)

2026-11-07. Prototipo descartable: `desktop/proto/glass` (crate suelto, `gpui-pre =0.3.11` +
`gpui-pre-platform`, `default-features = false` + `windows-manifest`; `windows 0.62` como GPUI).
PC del usuario: Windows 11 (26300), un monitor 1920×1080 al 100 %, 16 hilos. Build release,
`BAKIN_MUTE=1`, ventana 960×600 que **nunca toma el foco** (`focus: false`, sin `activate_window`;
el arnés verificó en cada corrida que el primer plano no pasó al prototipo).

## Cómo se corre

```
cargo build --release --manifest-path desktop/proto/glass/Cargo.toml     # CARGO_TARGET_DIR=D:\bakin-proto-target
bakin-proto-glass --mode a|mica|b|c|c-same [--still|--animate] [--seconds N --measure out.json]
pwsh desktop/proto/glass/measure.ps1 -Exe <exe> -Out <carpeta>              # todas las corridas
cargo build --release --features shot ...; bakin-proto-glass --mode b --shot b.png  # captura de la propia ventana
```

En la ventana hay chips para cambiar de modo en vivo. «Quieto» = una ventana nuestra estática
detrás (así no depende de lo que haya en el escritorio); «moviéndose» = una ventana nuestra con
barras animadas por GDI a ~60 fps detrás, 80 px más grande que la ventana. Ninguna de las dos
toma el foco y se cierran solas.

## Números (muestra de 5 a 15 s)

| Modo | Atrás | GPU proceso | GPU dwm.exe | CPU (máquina / un núcleo) | Private WS | Primer cuadro | Cuadros de la capa/s |
|---|---|---|---|---|---|---|---|
| (a) `Blurred` (acrílico) | quieto | 0 % | 1,2 % | 0 % / 0 % | 17,5 MB | 162 ms | — |
| (a) `Blurred` | moviéndose | 0 % | 1,0 % | 0,02 % / 0,35 % | 17,5 MB | 152 ms | — |
| (a) `MicaBackdrop` | quieto | 0 % | 0 % | 0,11 % / 1,7 % | 17,7 MB | 134 ms | — |
| (a) `MicaBackdrop` | moviéndose | 0 % | 0,1 % | 0 % | 17,5 MB | 134 ms | — |
| (b) frost propio | quieto | 0 % | 0 % | 0,06 % / 1,0 % | 36,4 MB | 146 ms | — |
| (b) frost propio | moviéndose | 0 % | 0 % | 0 % | 24,6 MB | 146 ms | — |
| (b) + `GPUI_DISABLE_DIRECT_COMPOSITION=1` | quieto | 0 % | 0,2 % | 0,02 % | 24,6 MB | 150 ms | — |
| (b) + sin DComp | moviéndose | 0 % | 0 % | 0 % | 24,6 MB | 147 ms | — |
| (c) capa DComp propia | quieto | 0 % | 0 % | 0 % | 29,7 MB | 136 ms | **0,09** |
| (c) capa DComp propia | moviéndose | 0 % | 1,1 % | 0,08 % / 1,2 % | 29,7 MB | 354 ms | 22 (retraso p50 3 ms, p95 29 ms) |
| (c) minimizada | quieto | 0 % | 0,1 % | 0,02 % | 29,7 MB | 169 ms | 0 (captura soltada: `releases = 1`) |
| (c) misma HWND (`c-same`) | quieto | 0 % | 0 % | 0,2 % | 29,5 MB | 138 ms | 0 |
| (c) misma HWND | moviéndose | 0 % | 1,0 % | 0 % | 29,7 MB | 139 ms | 0 (ver abajo) |

* **GPU**: PDH `\GPU Engine(pid_*)\Utilization Percentage`, todos los motores sumados. El del
  proceso da 0,00 en todas las corridas: el trabajo es demasiado chico para la resolución del
  contador (con (c) moviéndose, `Running Time` marcó ~0,5 ms de 3D y ~0,7 ms de copia en los
  primeros 7 s, si la unidad es 100 ns como parece). El costo de componer lo paga dwm.exe:
  0–1,2 %, igual de chico en los tres modos.
* **Private WS** varía ±10 MB entre corridas del mismo modo (b quieto: 24,6–36,4; una prueba
  suelta de (c) dio 74,7 MB la primera vez y 29–30 todas las demás).
* **Primer cuadro**: proceso creado → primer `on_next_frame`. 134–169 ms salvo una corrida de 354.
* (b) arma sus imágenes en **15 ms** (fondo 960×600 + blur a media resolución + recortes).

## Qué anduvo y qué no

**(a) DWM.** `Blurred` y `MicaBackdrop` existen en gpui-pre 0.3.11 y se cambian en caliente
(`set_background_appearance`). Costo nulo para Bakin. *No lo pude mirar*: no capturo el
escritorio, así que si el acrílico/Mica se ve bien detrás de la interfaz (y si Mica se aplica
sobre una ventana sin marco) lo tiene que mirar el usuario abriendo el prototipo.

**(b) Frost propio — igual al de hoy.** Fondo procedural de `app.js` portado (mismas luces,
mismo grano con la misma semilla), desenfocado una vez a media resolución en CPU (gaussiana σ =
28 px como `--gm-blur-lg`, + `saturate(160%)`), cada panel = recorte + tinte `--gm-tint-dark` +
borde + sombra `--gm-lift`. Comparado con la misma maqueta renderizada por Chromium con el
glass-midas vendorizado (`reference.html`, `material="frost" variant="lite"`, la variante de las
tarjetas grandes de Bakin): **diferencia media 0,7/255 en el vidrio liso**, el borde a ±6/255.
Detalles: la sombra interna de 0,5 px de `--gm-rim` GPUI no la dibuja (spread subpíxel); se
reemplazó por un borde de 1 px al 27 % (lo que mide el web). En los bordes del panel el CSS hace
espejo del fondo y nosotros tomamos el fondo real de al lado: no se nota con este fondo suave. El
borde refractado de las tarjetas chicas (tier `refract`) no está: eso sería shader propio.

**(c) Capa DirectComposition propia.** Anda: Desktop Duplication + espejo en GPU parchado por
rectángulos sucios + Dual Kawase (1/2 → 1/16 → 1/2) + saturación, tope 30 fps, se suelta al
minimizar/ocultar/cloak, con app a pantalla completa adelante (`SHQueryUserNotificationState`) y
reintenta a los 2 s tras `ACCESS_LOST`. **Lo capturado nunca pasa por la CPU**: solo
`CopySubresourceRegion` GPU→GPU a texturas DEFAULT; no hay STAGING ni `Map` (comentado en
`layer.rs`). No se guardó ningún cuadro capturado. Lo que se aprendió:

1. **`CreateTargetForHwnd(hwnd_de_gpui, FALSE)` compone, pero no sirve solo** (`c-same`): la
   afinidad de captura es por HWND, así que esa capa no se puede excluir sin excluir también la
   interfaz; la duplicación ve nuestra propia capa bajo la ventana y todo lo de adentro es eco.
   Resultado: 0 cuadros, no refracta lo de atrás.
2. **La forma que anda (`c`)**: la capa en una ventana aparte, click-through, que nunca se
   activa, **dueña** de la ventana de GPUI (así queda siempre justo debajo), con
   `WDA_EXCLUDEFROMCAPTURE` **solo en ella**; la interfaz sigue saliendo en capturas/OBS/Discord.
   Esquinas redondeadas con `DWMWCP_ROUND` para que no asome. Contra: lo que la duplicación ve
   bajo la ventana incluye la interfaz translúcida, que se mezcla (borroneada) con lo de atrás.
3. **Eco**: aunque la capa está excluida, DWM igual reporta su rectángulo como sucio en el
   cuadro siguiente (a veces dos veces, y fusionado con otros cambios de la pantalla). Sin
   filtrar, la capa se redibujaba sola a 30 fps con el escritorio quieto. Con el filtro (el
   cuadro siguiente a nuestro present y cualquier rect idéntico a la ventana no cuentan; los
   bordes del blur se copian pero no disparan dibujo): **0,09 cuadros/s quieto**. Costo: un
   cambio real que coincida justo con ese cuadro se ve recién con el próximo cambio.
4. Los rectángulos sucios de DXGI **no descartan lo tapado**: una terminal que se actualiza
   detrás de otras ventanas igual ensucia la zona. Por eso el margen del blur solo copia.

**Composición sin artefactos**: no lo pude verificar a ojo (no capturo el escritorio). Lo tiene
que mirar el usuario: `--mode c --seconds 0` y mover algo detrás.

## Compuerta Z-GO, filas de Z2

| Condición | Veredicto |
|---|---|
| (b) frost se ve como el `material="frost"` de hoy | **Pasa en números** (0,7/255); falta el ojo del usuario: `compare-b-vs-web.png` (izquierda GPUI, derecha web). |
| (c) compone debajo de GPUI sin artefactos y cuesta cero quieto | **Cuesta cero: pasa** (0,09 cuadros/s, 0 % GPU, 0 % CPU; minimizada suelta la captura). **Sin artefactos: pendiente del ojo del usuario.** Solo vale con la capa en ventana propia; la variante «misma HWND» del plan no refracta (falla). |
| Z10 (parte vidrio) | Verde: ≤ 37 MB y ≤ 354 ms en todos los modos (sin la lista ni las portadas de Z6). |

Sin juego atrás ni PresentMon: eso es Z3, lo corre el usuario.
