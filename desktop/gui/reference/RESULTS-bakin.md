# Piezas de Bakin en GPUI: comparación con la web (2026-11-07)

> **Histórico.** B3 (2026-12-07) borró la app web; con ella se fueron las páginas
> `bakin-*.html`, `ref.css`/`ref.js`, `gen_pages.py`, `compare.ps1` y las capturas
> `compare/bakin-*`, `frame-*`, `music-*`, `downloads-*`, `convert-*`, `hub-*` (enlazaban
> `desktop/ui/app.css` e `index.html`, que ya no existen). Lo de abajo queda como registro.

Las 15 piezas propias de Bakin (`desktop/gui/src/bakin/`) dibujadas en nativo y en la web con el
**mismo estado de muestra**, lado a lado. QA C160–C162.

## Cómo se hace

* **Nativo**: `bakin --piece <nombre> --shot <png>` abre una ventana nuestra, sin barra de título
  ni fondo procedural (la página web tampoco los tiene), con la pieza a 16 px de la esquina sobre
  `--c-base`. Se muestra sin activar, se manda al fondo del orden de ventanas y se ubica lejos de
  donde está el puntero (se lee, nunca se mueve); `BAKIN_HOME` de prueba. `PrintWindow`.
* **Web**: `bakin-<nombre>.html` carga lo mismo que `index.html` (glass-midas `styles.css`,
  `tokens.css`, `app.css`) más los tokens del núcleo de glass-midas; el marcado es el de `app.js` /
  `index.html` (`rowFor`, `musicHeader`, `tileFor`, `#player`, `dlRow`…). Lo que solo hacen el
  puntero o los scripts (hover, `body.selecting`, `anchorTo` de los menús, `--gm-fill`) está en
  `ref.css` / `ref.js`, copiado de `app.css` y de glass-midas. Edge headless con perfil temporal, a
  escala 1. Sin CDP, sin ventanas de la app. Las páginas se regeneran con `gen_pages.py`.
* **Diferencia**: `bakin-compare diff` → `compare/bakin-<nombre>.png` (**nativo · web · diferencia
  en rojo**). Cuenta solo donde hay algo dibujado: `% distinto` = píxeles con algún canal a más de
  24; `% distinto (±1 px)` = sin un píxel parecido a 1 px en la otra imagen (texto corrido medio
  píxel es el mismo texto).
* Todo junto: `pwsh desktop/gui/reference/compare.ps1 [pieza…]` (antes:
  `cargo build -p bakin --features bakin/shot`). Imágenes generadas (`bakin-compare assets`).

## Resultados

| Pieza | % distinto | ±1 px | Lectura |
|---|---:|---:|---|
| crop-box | 0,4 | 0,4 | igual |
| photo-tile | 2,7 | 2,2 | igual salvo el zoom del hover y el tick (abajo) |
| download-row | 4,2 | 2,7 | igual |
| hotkey | 4,9 | 4,2 | igual |
| music-row | 9–12 | 5–8 | igual salvo el tick y el ♥ (abajo) |
| player-bar | 35,1 | 16,2 | misma geometría; texto y glifos |
| eq | 19,4 | 15,9 | igual salvo el pulgar de los deslizadores |
| qr | 19,4 | 17,4 | QR idéntico; texto (fuente, `letter-spacing` del código) |
| sidebar | 25,2 | 17,1 | misma geometría; texto e interletrado de los títulos |
| list-header | 38,3 | 30,7 | texto de 12 px; el tick «algunos» (abajo) |
| color-dots | 43,1 | 37,6 | misma grilla y popover; el arcoíris y el anillo del elegido |
| top-tabs | 49,6 | 41,3 | misma geometría; texto de 14 px |
| lyrics | 59,2 | 41,3 | mismas líneas y centrado; texto de 16 px |
| context-menu | 61,5 | 56,0 | misma geometría (176 px, ítems de 36); solo texto |
| split-button | 78,5 | 64,8 | misma geometría del menú; solo texto |

Los porcentajes altos son de piezas **casi todo texto** (menús, pestañas, letra): ahí lo
dibujado es letra y una letra rasterizada distinto cuenta entera. Mirando las PNG, en todas las
piezas coinciden posiciones, tamaños, radios, colores y estados; lo que difiere está abajo.

## Lo que no coincide (y por qué)

1. **La letra.** La web usa «Segoe UI Variable Text» con el rasterizado de Chromium (escala de
   grises, trazo algo más grueso); el nativo, «Segoe UI» (`components::FONT_FAMILY`, de la otra
   tanda) con DirectWrite de GPUI. Probé «Segoe UI Variable Text» en el nativo: la diferencia baja
   apenas 0,6–3,3 puntos (menú 61,5→58,2, letra 73,1→70,3, filas 12,4→11,8); el resto es el rasterizador. Queda
   como propuesta para `components` (no lo cambié: no es de esta tanda). Tampoco hay
   `letter-spacing` en GPUI: los títulos chicos en mayúsculas (`.card h3`, 0,08em) y la clave LAN
   (0,08em) quedan más apretados.
2. **Los ticks.** El `styles.css` de glass-midas que carga la app **no trae `check.css`**: en la web
   los `.gm-check` (tick de filas, «Seleccionar todo», tick del mosaico) son las casillas nativas de
   Chromium en modo oscuro (gris, el «algunos» como un guion gris). El nativo dibuja el
   `.gm-check` de glass-midas (caja de 20 px, relleno claro, tinta con ✓ o guion). Es un hallazgo de
   la web, no del nativo: conviene pedir `check.css` en el bundle (`docs/glass-midas-component-requests.md`).
3. **El ♥ de la fila sin favorito**: en la web es el carácter con `-webkit-text-stroke`; GPUI no
   tiene trazo de texto, así que es el corazón SVG del reproductor a 11 px. Mismo lugar, contorno
   apenas distinto.
4. **El hover del mosaico**: la web agranda la foto a 1,04 con transición; el nativo no (sería
   redimensionar la miniatura del caché en cada hover). El tick y «Fondo N» sí se comportan igual.
5. **Deslizadores**: el pulgar web es el de Chromium (`::-webkit-slider-thumb` con sombra
   `0 1px 3px`); el nativo es un círculo blanco con la misma sombra. 1–2 px de diferencia en el
   borde; el EQ apagado (0,45) y la banda A–B coinciden.
6. **El arcoíris del filtro vacío**: la web es un `conic-gradient`; GPUI no tiene degradados
   cónicos y lo pinto en 30 gajos. El anillo del color elegido es `outline` en la web (cuadrado
   redondeado por el navegador) y un círculo en el nativo.
7. **Menú: «Hasta (B)» deshabilitado** se ve atenuado en el nativo; en la web `gm-menu` no estiliza
   `:disabled` y se ve igual que los demás (aunque no se puede elegir). Lo dejo atenuado a
   propósito (se entiende mejor). La web no pinta en rojo «Eliminar» en los menús: el nativo
   tampoco (la API `danger()` existe para quien la necesite).
8. **El indicador de «descargando»** (meter sin total, punto de la pestaña): la web los anima en
   bucle; las animaciones de Bakin nativo no hacen bucles (A11), así que el meter sin total queda
   quieto en el 35 %. Hay que decidir cómo se muestra «ocupado» sin bucle (¿un latido de 250 ms al
   llegar cada evento?).
9. **Letra centrada**: la web usa `scrollIntoView` suave; el nativo calcula el desplazamiento
   suponiendo una línea por verso (un verso que se parte en dos corre el centrado unos píxeles).
10. **Cosas que agregué y la web no tiene**: «Temporizador» se ve **presionado** mientras hay un
    temporizador (pedido de la tarea; la web solo muestra la línea verde); las acciones de una fila
    de Descargas aparecen **al pasar el puntero o con el foco** (la web las muestra siempre; la
    fila «Bajando ahora» las sigue mostrando siempre); cada verso de la letra es un tab stop de 24 px
    (en la web es un `<p>` de 21,6 px solo con mouse).

## Placeholders (ya no están)

**2026-11-07, segunda tanda:** `bakin/placeholders.rs` se borró. Las piezas usan el `Check` del kit
(en filas y mosaicos, su forma `mark()`, que no es parada de Tab), su `Slider` (que ganó vertical, la
banda A–B, el clic derecho y `dim`) y su `Toggle`; el `Menu` base ganó ítems deshabilitados, de
verificación (✓ verde), «elegido» (verde sin ✓) y segunda línea, y el menú de clic derecho, «Aleatorio
⌄» y el «+» de las pestañas son ese `Menu`. Lo que sigue es cómo era antes.

### Placeholders usados (privados, en `bakin/placeholders.rs`)

Mientras la otra tanda arma los genéricos en `components/`: **Check** (`.gm-check`), **Slider**
(`gm-slider`, horizontal y vertical, arrastre, clic, flechas) y **Toggle** (`.gm-toggle`). Además
el **menú** de las piezas (`context_menu.rs`) es propio porque el `Menu` base no tiene ítems
deshabilitados, ítems de verificación (✓ / elegido en verde) ni segunda línea; usa el mismo vidrio.
Cuando existan los genéricos, las piezas pasan a usarlos y este archivo se borra.

## Segunda tanda (2026-11-07): las filas ⚠️ de la checklist

`pwsh desktop/gui/reference/compare.ps1 viewer wallhaven-grid queue progress-ring pause-banner catalog
spotify-row drop-zone cover disclosure password toasts` (las páginas web salen de `gen_pages.py`, al
final; las imágenes nuevas, de `bakin-compare assets`). QA C184, C185.

| Pieza | % distinto | ±1 px | Lectura |
|---|---:|---:|---|
| viewer | 1,6 | 1,3 | igual: escenario, barras con degradé, flechas, panel de detalles |
| cover | 2,3 | 2,0 | igual (fila, reproductor, álbum, artista) |
| disclosure | 5,7 | 4,1 | igual; el ▸/▾ es un carácter (la web lo rota) |
| password | 5,8 | 2,5 | igual salvo el ojo, que la web no tiene (a propósito) |
| catalog | 12,8 | 11,2 | misma geometría; las casillas web son las de Chromium (falta `check.css`, hallazgo ya anotado) |
| wallhaven-grid | 14,6 | 13,6 | mismas filas y anchos (`justify` = el flex-wrap con el espaciador 999); la miniatura generada se recorta distinto |
| progress-ring | 14,9 | 12,7 | mismo anillo; el arco nativo es un polígono fino y el número usa el texto de GPUI |
| pause-banner | 18,3 | 17,9 | misma caja y tono; texto de 13 px |
| toasts | 45,6 | 43,0 | el aviso pasó a 16 px como la página; el chip de acción del kit es de 14 (la web hereda 16) |
| queue | 52,7 | 52,4 | **a propósito distinto**: la fila nativa de la cola es la compacta (portada, título/artista, duración); la web usa la fila entera de la lista con columnas vacías |
| drop-zone | 59,3 | 52,1 | misma tarjeta, vacío y anillo de «soltar aquí»; casi nada dibujado (el % es de poco texto corrido) |
| spotify-row | 83,1 | 78,0 | mismas columnas; la web apila insignia y «Otro…» y sus filas son más altas, el selector web de la página es una aproximación estática de `gm-select`, y las casillas son las de Chromium |

Lo que no coincide a propósito: el anillo de descargas sin total no gira (A11, nada en bucle); el visor
no esconde el puntero al quedar quieto (GPUI no tiene `cursor: none`; las barras sí se desvanecen);
la cola se ordena también con **Alt+↑/↓** y Supr (la web no tiene forma con teclado); el campo de la
clave tiene el ojo para ver lo que pegaste; los avisos con la misma `key` se actualizan en el lugar
(como la web) y son tres como mucho.

## Hallazgos de paso

* GPUI entra en pánico si un elemento recibe dos `.hover()`: `round_button` ya no trae hover propio
  (`chip_hover` o el del que lo usa). La prueba de capa 1 que dibuja todas las piezas lo atrapa.
* Un `border` en un botón achica lo de adentro y los límites del registro (el ♥ presionado medía
  22 px): el borde de «presionado» es un anillo interior (`BoxShadow` inset).
* Los menús de glass-midas se centran bajo su ancla con 8 px (`anchorTo`), también los de clic
  derecho (centrados en el puntero): el nativo hace lo mismo (`Anchor::TopCenter`).

## Pantallas enteras (α6, `compare.ps1 -Screen`, 2026-11-11)

Descargas, Convertir y el hub en «Un enlace», la ventana nativa abierta en cada una en una copia de
prueba (`BAKIN_START`, las filas de muestra de `FakeDownloads`) contra el marcado de `index.html` con
las mismas filas (`bakin-compare screen-page`). Diferencia a 1280 / 980 px:

| Pantalla | 1280 | 980 |
|---|---|---|
| Descargas | 6,6 % | 8,6 % |
| Convertir | 3,7 % | 4,8 % |
| Hub «Un enlace» | 48 % | 44 % |

Arreglado al comparar: el hub mide 72rem con la navegación a la izquierda (antes 448/720 px con
pestañas que se salían del diálogo), la sección «Un enlace» tiene su guía, su ayuda y la tarjeta
«Tus «Me gusta» de YouTube Music»; en Descargas, los títulos de sección en versalitas como `.card h3`,
«Pausar» / «Limpiar las listas» sin relleno y «Ver el registro ▸» como enlace.

Queda distinto, a propósito o para después: los Seguidos viven en la lateral nativa (en la web, una
tarjeta debajo); en «Con problemas» la web pone el motivo debajo del título y la nativa en la
columna de estado; «Abrir carpeta» está en cada fila nativa y en la cabecera de «Listas · hoy» en la
web. El hub de la web se dibuja a mano en la página de referencia (gm-dialog se arma con JS, que no
carga desde file://): sin el vidrio ni su ancho, así que su número no sirve todavía; mirar la imagen.
