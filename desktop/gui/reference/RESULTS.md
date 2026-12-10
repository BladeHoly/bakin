# El kit nativo comparado con glass-midas (PLAN-1.0 A4)

Cada componente del kit de `bakin-ui` dibujado en el mismo estado que su versión web, lado a
lado: `compare/<componente>.png` (izquierda nativo, derecha web; una fila por estado: reposo,
puntero encima, foco de teclado). Contenido generado (nombres y números inventados).

## Cómo se hace

```
cd desktop
cargo build -p bakin --features shot
python gui/reference/compare.py            # o --only select,slider
```

1. **Nativo**: `bakin --kit-shots DIR` abre, para cada muestra de `bakin_ui::kit_gallery`, una
   ventana propia **fuera de la pantalla** (x = -8000) y **sin foco**, con el fondo plano de Bakin
   (`--c-base`), la pone en el estado (un movimiento de puntero *sintético dentro de la ventana* o
   el foco movido dentro de ella: el mouse real, el teclado y la ventana de adelante no se tocan) y
   la captura con `PrintWindow`.
2. **Web**: `reference/<componente>.html` carga glass-midas tal como lo tiene Bakin
   (`ui/vendor/glass-midas/core/tokens.css` + `components/styles.css`), `ui/tokens.css`, las reglas
   de `app.css` que tocan ese componente (copiadas en la página, con su línea) y `kit.css` (la base
   oscura, la letra y las barras finas de `app.css`). Edge **headless** la fotografía al mismo
   tamaño y escala; sin ventana, sin CDP, con un perfil descartable.
3. `bakin --compose` arma las hojas y calcula la diferencia: **% de píxeles distintos** (algún canal
   difiere en más de 40/255; menos que eso es el suavizado de un mismo borde) y la diferencia media
   por canal (0–255). Todo queda en `compare/diff.json`.

Los estados *hover* y *focus* en la web se fuerzan con clases (`?hover=<id>`, `?focus=<id>` →
`.x-hover` / `.x-focus`) que repiten **palabra por palabra** lo que glass-midas o `app.css` le dan a
`:hover` y `:focus-visible` (un navegador headless no puede pasar el puntero). Lo que el JS abre en
la capa superior (la lista del select, los resultados, el popover) está escrito ya abierto, donde lo
pone `anchorTo` (8 px debajo, centrado).

## Resultado (2026-11-07, escala 100 %)

| Componente | % píxeles distintos | Media | Por estado |
|---|---:|---:|---|
| Select | 1,63 | 2,41 | reposo 1,65 · hover 1,62 · foco 1,62 |
| Slider | 0,11 | 0,22 | reposo 0,01 · hover 0,30 · foco 0,01 |
| Toggle y fila de ajuste | 0,95 | 0,78 | reposo 0,93 · foco 0,97 |
| Check (con «algunos») | 1,37 | 1,68 | reposo 1,37 · foco 1,37 |
| Cantidad | 1,54 | 2,35 | reposo 1,28 · hover 1,28 · foco 2,06 |
| Campo, grupo y etiqueta | 0,97 | 1,12 | reposo 0,97 · hover 0,97 · foco 0,98 |
| Insignias | 2,15 | 1,81 | reposo |
| Medidor | 6,43 | 6,94 | reposo (el indeterminado, ver abajo) |
| Pestañas y segmentado | 3,68 | 3,16 | reposo 3,61 · foco 3,74 |
| Búsqueda con resultados | 5,01 | 5,12 | reposo 4,87 · foco 5,16 |
| Popover | 0,07 | 0,37 | reposo |
| Ayuda (tooltip) | 0,02 | 0,13 | reposo |
| Estadísticas | 3,62 | 3,65 | reposo |
| Estado vacío | 2,37 | 2,33 | reposo |
| Nota | 0,57 | 0,77 | reposo |
| Registro | 5,29 | 3,99 | reposo |
| Barra de selección | 3,47 | 4,13 | reposo 3,47 · hover 3,47 · foco 3,47 |
| Enlace, código y tecla | 2,44 | 2,63 | reposo 2,37 · hover 2,59 · foco 2,37 |
| Barra de desplazamiento | 2,09 | 2,44 | reposo |

Lo que queda en esos porcentajes es casi todo **texto**: GPUI y Chromium suavizan la letra con
motores distintos (DirectWrite en escala de grises contra Skia), así que cada glifo difiere en
sus bordes aunque la letra, el tamaño, el peso, la línea y la posición sean los mismos. Por eso las
muestras con mucho texto chico (registro monoespaciado, búsqueda, estadísticas) dan más que las que
son casi todo forma (popover, slider, toggle). Mirando las hojas no hay diferencias de espaciado,
radios, colores, bordes ni estados más allá de lo que sigue.

## Lo que no coincide (y por qué)

* **Medidor indeterminado.** En la web la barra se desliza en bucle; la interfaz nativa no anima
  nada en bucle (A11: la GPU en reposo, C147), así que muestra el aspecto de «reducir movimiento»
  quieto: la barra entera al 55 %. Es la mayor parte del 6,43 % del medidor. **A propósito.**
* **Medidor con número.** La web lo dibuja con `mix-blend-mode: difference`; GPUI no mezcla
  colores, así que el número es tinta al 69 % (o tinta inversa cuando la barra pasa la mitad). Se ve
  igual sobre el fondo; difiere solo donde el número cruza el borde de lo lleno.
* **Tooltip.** El `title` de la web lo dibuja WebView2/Windows y no se puede capturar headless. Se
  compara con la etiqueta que Bakin sí dibuja, `.pl-hover` (el tiempo bajo el puntero del
  reproductor): misma caja, letra y color. En la app nativa aparece junto al puntero tras la espera
  de siempre (`hint("…")`, `IconButton` lo pone solo).
* **Foco del slider.** Hoy, en la app web, el reproductor **no muestra el anillo de foco** en sus
  sliders: la regla `#player gm-slider input::-webkit-slider-thumb { box-shadow: … }` de `app.css`
  (línea 832) pisa el `:focus-visible` de glass-midas. Es un defecto de la web (DESIGN §7: el foco
  se ve). El nativo muestra el anillo en la perilla y la página de referencia fuerza el de
  glass-midas para comparar. Arreglarlo en `app.css` es una línea, queda para cuando se toque el
  reproductor web (o se borra en β).
* **Barra de desplazamiento.** La de Chromium ( `scrollbar-width: thin`) tiene 11 px de columna,
  un pulgar de 6 px y dos flechitas; la nativa copia eso. Diferencias: las flechas son triángulos
  dibujados (las de Chromium son un poco más finas) y el pulgar no se oscurece al pasar el puntero.
  Mide menos de 24 px, como toda barra fina: es la excepción a `--hit-min` (no es una parada de
  Tab; el teclado desplaza el contenido).
* **Subrayado del enlace.** GPUI pone el subrayado donde dice la fuente, sin
  `text-underline-offset: 3px`: queda ~1 px más arriba.
* **Campo de búsqueda.** La caja web mide 1 px más (la altura propia del `<input>` de Chromium);
  los resultados quedan 1 px más abajo.
* **Pestañas y segmentado con el teclado.** Las flechas, Inicio y Fin funcionan como en la web,
  pero cada pestaña es además una parada de Tab (la web deja solo la elegida). Así lo hace el
  `Segmented` base y así lo comprueba la prueba de orden de Tab de la galería.
* **Select.** El foco queda en el botón mientras la lista está abierta (la web lo pasa a la lista);
  para el teclado es lo mismo: flechas, Inicio, Fin, RePág/AvPág, letras, Enter/Espacio, Escape y
  Tab hacen lo de gm-select, y Escape no cierra el diálogo de afuera.
* **Bordes de la ventana.** El borde fino de la ventana es de DWM (`DWMWA_BORDER_COLOR`, el mismo
  rgb(42, 44, 50) de la app Tauri) y los 8 bordes para cambiar el tamaño son los de Windows: no salen
  en `PrintWindow` ni en una página web, así que no tienen hoja; lo cubre una prueba del color
  (`window::tests::the_edge_is_the_tauri_apps_hairline`).

## Lo que se arregló en lo que ya existía, al compararlo

* La letra pasó a **Segoe UI Variable Text** (la de `app.css`; era Segoe UI) y la altura de línea
  «normal» se calcula como Chromium (ascenso y descenso redondeados por separado: 14,4 px → 20).
* **Anillo de foco**: una sombra de GPUI se pinta debajo de toda la caja, así que en los rellenos
  translúcidos del kit (10 % de blanco) se veía como un relleno blanco. Ahora es un aro de 2 px
  afuera del elemento (`kit::focus_ring_el`), en todo el kit y en `Button`, `Chip` y `TextField`.
* **Borde y gota** (`--gm-rim`, la gota del elegido) como capa encima: un borde de GPUI agrandaba
  2 px lo elegido (el `Chip` elegido, el segmento, la opción activa).
* **Chip** con las medidas de `.gm-chip` (0,45em 1,1em, alto mínimo 2,5em: 35 px a 14 px).
* **Segmentado** de vidrio *frost* como el selector de vista de Bakin (`material="frost"`), con
  el relleno vertical de `.gm-segment`.
* El campo de gpui-kit traía su propio relleno y tamaño de letra: el kit lo anula y lo centra en la
  línea (`InputGroup`, `Search`).
