package main

import "fmt"

// The states of each area (B13: «2-3 smokes al mismo tiempo sacando fotos a todas las cosas»).
// Ids are shared by both sides wherever the native window kept the web's (most of them); a
// target that differs gets its own `n:` / `w:` step. `^prefix` (native) is the first visible node
// whose id starts with prefix (`^row-#3`: the third).

const photosTab, photosTabW = "n:click view-photos", "w:click css:#view button[value=photos]"

const playFirst = "w:js (async () => { const w = (ms) => new Promise((d) => setTimeout(d, ms)); document.getElementById('mus-play').click(); await w(1500); await window.__TAURI__.core.invoke('player_call', { cmd: { cmd: 'pause' } }); await w(300); })()"

// both sides: the list plays, then pauses (the native window's own player)
const playPauseN1, playPauseN2, playPauseN3 = "n:click mus-play", "n:wait 1500", "n:click player-play"

// a: Música, the player and the mini.
func areaMusic() []*state {
	list := []*state{
		{Name: "musica-todo", Note: "Música › Todo, lleno (40 temas generados)"},
		{Name: "musica-vacia", Env: map[string]string{"B13_EMPTY_LIB": "1"}, Note: "biblioteca vacía"},
		{Name: "musica-hover-fila", Steps: both("n:hover ^row-#2", "w:hover css:.lib-row:nth-of-type(2)")},
		{Name: "musica-foco-busqueda", Steps: both("focus lib-q")},
		{Name: "musica-foco-tab", Steps: both("tab 3"), Note: "tres Tab desde el arranque"},
		{Name: "musica-busqueda", Steps: both("type lib-q Marea", "wait 700")},
		{Name: "musica-busqueda-sin-resultados", Steps: both("type lib-q zzqx", "wait 700")},
		{Name: "musica-seleccion", Steps: both("click btn-select", "n:click ^row-#1", "n:click ^row-#3", "w:click css:.lib-row:nth-of-type(1)", "w:click css:.lib-row:nth-of-type(3)")},
		{Name: "musica-menu-fila", Steps: both("n:right ^row-#2", "w:right css:.lib-row:nth-of-type(2)")},
		{Name: "musica-menu-mas", Steps: both("click mus-more")},
		{Name: "musica-menu-aleatorio", Steps: both("click mus-shuffle-more")},
		{Name: "musica-albumes", Steps: both("n:click mv-albums", "w:click css:#music-views [data-mview=albums]")},
		{Name: "musica-artistas", Steps: both("n:click mv-artists", "w:click css:#music-views [data-mview=artists]")},
		{Name: "musica-estadisticas", Steps: both("n:click mv-stats", "w:click css:#music-views [data-mview=stats]")},
		{Name: "musica-cola", Steps: both("n:click mv-queue", "w:click css:#music-views [data-mview=queue]")},
		{Name: "musica-eliminadas", Steps: both("n:click mv-deleted", "w:click css:#music-views [data-mview=deleted]")},
		{Name: "musica-compacta", Steps: both("click mus-more", "n:click mus-compact", "w:click css:#mus-menu [value=compact]", "key? escape")},
		{Name: "musica-nueva-playlist", Steps: both("click btn-new-playlist")},
		{Name: "musica-lateral-plegada", Steps: both("key ctrl-b")},
		{Name: "reproductor-pausado", Steps: both(playPauseN1, playPauseN2, playPauseN3, playFirst), Note: "un tema cargado y en pausa"},
		{Name: "reproductor-hover-volumen", Steps: both(playPauseN1, playPauseN2, playPauseN3, playFirst, "n:hover player-mute", "w:hover? pl-mute")},
		{Name: "mini-barra", Mini: true, Steps: both(playFirst, "w:js window.__TAURI__.core.invoke('mini_open')", "w:wait 1500", "n:act mini::ShowBar"),
			MiniSteps: both("js window.__TAURI__.core.invoke('mini_layout', { layout: 'bar' })")},
		{Name: "mini-tarjeta", Mini: true, Steps: both(playFirst, "w:js window.__TAURI__.core.invoke('mini_open')", "w:wait 1500", "n:act mini::ShowCard"),
			MiniSteps: both("js window.__TAURI__.core.invoke('mini_layout', { layout: 'card' })")},
		{Name: "mini-hover", Mini: true, Steps: both(playFirst, "w:js window.__TAURI__.core.invoke('mini_open')", "w:wait 1500", "n:act mini::ShowBar", "n:act mini::HoverOn"),
			MiniSteps: both("js window.__TAURI__.core.invoke('mini_layout', { layout: 'bar' })", "hover m-title")},
		{Name: "mini-menu", Mini: true, Steps: both(playFirst, "w:js window.__TAURI__.core.invoke('mini_open')", "w:wait 1500", "n:act mini::ShowBar", "n:act mini::OpenMenu"),
			MiniSteps: both("js window.__TAURI__.core.invoke('mini_layout', { layout: 'bar' })", "click m-more")},
		{Name: "musica-temporizador", Steps: both(playPauseN1, playPauseN2, playPauseN3, playFirst, "n:click player-timer", "w:click pl-more", "wait 500")},
		{Name: "musica-etiquetar", Steps: both("click btn-select", "n:click ^row-#1", "w:click css:.lib-row:nth-of-type(1)", "click sel-tag", "wait 500")},
		{Name: "musica-agregar-playlist", Steps: both("n:right ^row-#2", "w:right css:.lib-row:nth-of-type(2)", "wait 400", "n:click row-addpl", "w:click css:#row-menu button[value=addpl]", "wait 500")},
		{Name: "musica-eliminar", Steps: both("n:right ^row-#2", "w:right css:.lib-row:nth-of-type(2)", "wait 400", "n:click row-delete", "w:click css:#row-menu button[value=delete]", "wait 500")},
		{Name: "musica-limpiar", Settle: 1000, Steps: both("click mus-more", "n:click mus-clean", "w:click css:#mus-menu [value=clean]", "wait 1500")},
		{Name: "musica-duplicados", Settle: 1000, Steps: both("click mus-more", "n:click mus-dupes", "w:click css:#mus-menu [value=dupes]", "wait 1500")},
		{Name: "musica-mejorar", Steps: both("click btn-select", "n:click ^row-#1", "w:click css:.lib-row:nth-of-type(1)", "click sel-more", "wait 300", "click sel-upgrade", "wait 600"), Note: "«Mejorar calidad…» desde la selección (la biblioteca generada no tiene temas de YouTube)"},
	}
	return append(list, miniMenuFrames()...)
}

// The mini's ⋯ menu while it opens (the user saw the mini's window stretch): one capture per
// moment after the click, each from a fresh mini, with the animations on (no BAKIN_NO_ANIM).
// Native: the probe's click on m-more; web: the button's click() in the mini page. A frame's
// time is from the click (plus the capture's own few ms).
func miniMenuFrames() []*state {
	var out []*state
	for _, ms := range []int{0, 16, 33, 50, 83, 120, 170, 250, 400, 700} {
		out = append(out, &state{Name: fmt.Sprintf("mini-menu-abriendo-t%04d", ms), Mini: true, Instant: true,
			Env:       map[string]string{"BAKIN_NO_ANIM": ""},
			Steps:     both(playFirst, "w:js window.__TAURI__.core.invoke('mini_open')", "w:wait 1500", "n:act mini::ShowBar", "n:wait 1500", "n:click m-more", fmt.Sprintf("n:wait %d", ms)),
			MiniSteps: both("js window.__TAURI__.core.invoke('mini_layout', { layout: 'bar' })", "wait 1200", "js document.getElementById('m-more').click()", fmt.Sprintf("wait %d", ms)),
			Note:      fmt.Sprintf("el menú ⋯ del mini %d ms después del clic, con las animaciones prendidas", ms)})
	}
	return out
}

const (
	hubLink  = "n:click btn-download"
	hubLinkW = "w:click btn-download"
	linkURL  = "https://music.youtube.com/watch?v=linklinklin"
)

// linkPickW: on the web, the link box's choice whose label matches (the way the smoke opens
// «Elegir formato y preset…»: gm-select with that item).
func linkPickW(re string) string {
	return fmt.Sprintf(`w:js (() => { const s = document.getElementById('go'); const it = s.source('%s').find((a) => /%s/i.test(a.label)); if (!it) throw new Error('sin la opción %s'); s.dispatchEvent(new CustomEvent('gm-select', { detail: it, cancelable: true, bubbles: true })); })()`, linkURL, re, re)
}

// b: Descargas, Convertir and the «Descargar» hub (link, catalogue).
func areaDownloads() []*state {
	return []*state{
		{Name: "descargas-vacia", Steps: both("n:click view-more", "n:click view-menu-downloads", "n:key escape", "n:click view-downloads", "w:click css:#view button[value=downloads]")},
		{Name: "descargas-llena", OwnLib: true, Steps: both(
			"click btn-download", "n:click hub-nav-link", "w:click css:#hub-nav [data-sec=link]", "n:type hub-link https://www.youtube.com/watch?v=slowslow001", "n:wait 500", "n:key down", "n:key enter", "w:type go https://www.youtube.com/watch?v=slowslow001", "w:wait 700", "w:key down", "w:key enter", "wait 800", "key? escape",
			"n:click view-more", "n:click view-menu-downloads", "n:key escape", "n:click view-downloads", "w:click css:#view button[value=downloads]"), Note: "una descarga en curso (la web de prueba baja en 2 s: se ve terminada)"},
		{Name: "descargas-error", OwnLib: true, Settle: 2500, Steps: both(
			"click btn-download", "n:click hub-nav-link", "w:click css:#hub-nav [data-sec=link]", "n:type hub-link https://www.youtube.com/watch?v=gonegone001", "n:wait 500", "n:key down", "n:key enter", "w:type go https://www.youtube.com/watch?v=gonegone001", "w:wait 700", "w:key down", "w:key enter", "wait 800", "key? escape",
			"n:click view-more", "n:click view-menu-downloads", "n:key escape", "n:click view-downloads", "w:click css:#view button[value=downloads]"), Note: "una descarga que falló (el motor falso de la web no falla: se ve terminada)"},
		{Name: "descargas-registro", Steps: both("n:click view-more", "n:click view-menu-downloads", "n:key escape", "n:click view-downloads", "w:click css:#view button[value=downloads]", "n:click dl-log-toggle", "w:click css:#view-downloads details > summary")},
		{Name: "convertir-vacio", Steps: both("n:click view-more", "n:click view-menu-convert", "n:key escape", "n:click view-convert", "w:click css:#view button[value=convert]")},
		{Name: "convertir-hover-soltar", Steps: both("n:click view-more", "n:click view-menu-convert", "n:key escape", "n:click view-convert", "w:click css:#view button[value=convert]", "hover cv-drop")},
		{Name: "pestanas-menu", Steps: both("click view-more")},
		{Name: "hub-enlace", Steps: both("click btn-download", "n:click hub-nav-link", "w:click css:#hub-nav [data-sec=link]")},
		{Name: "hub-enlace-escrito", Steps: both("click btn-download", "n:click hub-nav-link", "w:click css:#hub-nav [data-sec=link]", "n:type hub-link https://www.youtube.com/watch?v=abc", "w:type go https://www.youtube.com/watch?v=abc", "wait 800")},
		{Name: "hub-enlace-invalido", Steps: both("click btn-download", "n:click hub-nav-link", "w:click css:#hub-nav [data-sec=link]", "n:type hub-link esto no es un enlace", "w:type go esto no es un enlace", "key enter", "wait 600")},
		{Name: "hub-enlace-foco", Steps: both("click btn-download", "n:click hub-nav-link", "w:click css:#hub-nav [data-sec=link]", "tab 2")},
		{Name: "hub-catalogo", Steps: both("click btn-download", "n:click hub-nav-catalog", "w:click css:#hub-nav [data-sec=catalog]")},
		{Name: "hub-catalogo-resultados", Settle: 1500, Steps: both("click btn-download", "n:click hub-nav-catalog", "w:click css:#hub-nav [data-sec=catalog]", "n:type hub-query Tema", "w:type cat-q Tema", "key enter", "wait 2500")},
		{Name: "hub-catalogo-sin-resultados", Settle: 1500, Steps: both("click btn-download", "n:click hub-nav-catalog", "w:click css:#hub-nav [data-sec=catalog]", "n:type hub-query zzqx nada", "w:type cat-q zzqx nada", "key enter", "wait 2500")},
		{Name: "hub-catalogo-error", Settle: 1500, Steps: both("click btn-download", "n:click hub-nav-catalog", "w:click css:#hub-nav [data-sec=catalog]", "n:type hub-query bloqueo", "w:type cat-q bloqueo", "key enter", "wait 2500"), Note: "YouTube contesta 429"},
		{Name: "hub-me-gusta-hover", Steps: both("click btn-download", "n:click hub-nav-link", "w:click css:#hub-nav [data-sec=link]", "hover hub-liked-go")},
		{Name: "herramientas", Steps: both("click btn-settings", "n:click set-nav-downloads", "w:click css:#settings-nav [data-sec=downloads]", "wait 400", "n:click btn-set-tools", "w:click btn-tools", "wait 800")},
		{Name: "presets", Steps: both("click btn-settings", "n:click set-nav-downloads", "w:click css:#settings-nav [data-sec=downloads]", "wait 400", "click btn-presets", "wait 800")},
		{Name: "hub-spotify", Steps: both("click btn-download", "n:click hub-nav-spotify", "w:click? css:#hub-nav [data-sec=spotify]"), Note: "la web no tiene la sección «Desde Spotify» en el hub (va por un enlace)"},
		{Name: "formato", Settle: 1000, Steps: both(hubLink, hubLinkW, "n:click hub-nav-link", "w:click css:#hub-nav [data-sec=link]", "n:type hub-link "+linkURL, "w:type go "+linkURL, "wait 900", "n:click hub-link-result-0", linkPickW("formato|format"), "waitfor md-go", "wait 1500"), Note: "«Elegir formato y preset…» de un enlace: «Descargar música o video»"},
		{Name: "seguir", Settle: 500, Steps: both(hubLink, hubLinkW, "n:click hub-nav-link", "w:click css:#hub-nav [data-sec=link]", "n:type hub-link "+linkURL, "w:type go "+linkURL, "wait 900", "n:click hub-link-result-2", linkPickW("seguir|follow"), "waitfor fw-go", "wait 800"), Note: "«Seguir…» de un enlace"},
		{Name: "presets-nuevo", Steps: both("click btn-settings", "n:click set-nav-downloads", "w:click css:#settings-nav [data-sec=downloads]", "wait 400", "click btn-presets", "wait 800", "click ps-new", "wait 600"), Note: "el editor de presets con uno nuevo"},
		{Name: "hub-spotify-enlace", OwnLib: true, Settle: 1500, Steps: both("click btn-download", "n:click hub-nav-link", "w:click css:#hub-nav [data-sec=link]", "n:type hub-link https://open.spotify.com/album/prueba", "n:wait 500", "n:key down", "n:key enter", "w:type go https://open.spotify.com/album/prueba", "w:wait 700", "w:key down", "w:key enter", "wait 2500")},
	}
}

// c: Imágenes, Wallhaven and the viewer.
func areaImages() []*state {
	return []*state{
		{Name: "imagenes-todo", Settle: 1500, Steps: both(photosTab, photosTabW)},
		{Name: "imagenes-vacia", Env: map[string]string{"B13_EMPTY_LIB": "1"}, Steps: both(photosTab, photosTabW)},
		{Name: "imagenes-hover", Settle: 1500, Steps: both(photosTab, photosTabW, "n:hover ^ph-#2", "w:hover css:.lib-tile:nth-of-type(2)")},
		{Name: "imagenes-seleccion", Settle: 1500, Steps: both(photosTab, photosTabW, "click btn-select", "n:click ^ph-#1", "n:click ^ph-#4", "w:click css:.lib-tile:nth-of-type(1)", "w:click css:.lib-tile:nth-of-type(4)")},
		{Name: "imagenes-menu", Settle: 1500, Steps: both(photosTab, photosTabW, "n:right ^ph-#2", "w:right css:.lib-tile:nth-of-type(2)")},
		{Name: "imagenes-colores", Settle: 1000, Steps: both(photosTab, photosTabW, "n:click lib-color-chip", "w:click lib-color-btn")},
		{Name: "imagenes-filtros-orden", Settle: 1000, Steps: both(photosTab, photosTabW, "click lib-sort")},
		{Name: "imagenes-eliminadas", Steps: both(photosTab, photosTabW, "n:click scope-deleted", "w:click css:#scopes [data-scope=deleted]")},
		{Name: "visor", Settle: 1500, Steps: both(photosTab, photosTabW, "n:double ^ph-#1", "w:double css:.lib-tile:nth-of-type(1)", "wait 800")},
		{Name: "visor-info", Settle: 1500, Steps: both(photosTab, photosTabW, "n:double ^ph-#1", "w:double css:.lib-tile:nth-of-type(1)", "wait 800", "key i")},
		{Name: "visor-encuadre", Settle: 1500, Steps: both(photosTab, photosTabW, "n:right ^ph-#2", "w:right css:.lib-tile:nth-of-type(2)", "wait 700", "n:click ph-menu-frame", "w:click css:button[value=frame]", "wait 800")},
		{Name: "imagenes-etiquetar", Settle: 1500, Steps: both(photosTab, photosTabW, "n:right ^ph-#2", "w:right css:.lib-tile:nth-of-type(2)", "wait 700", "n:click ph-menu-tag", "w:click css:#wallpaper-menu button[value=tag]", "wait 600")},
		{Name: "imagenes-eliminar", Settle: 1500, Steps: both(photosTab, photosTabW, "n:right ^ph-#2", "w:right css:.lib-tile:nth-of-type(2)", "wait 700", "n:click ph-menu-delete", "w:click css:#wallpaper-menu button[value=delete]", "wait 600")},
		{Name: "imagenes-otra-medida", NativeOnly: true, Settle: 1500, Steps: both(photosTab, "n:right ^ph-#1", "wait 700", "n:click ph-menu-redl", "wait 600"), Note: "«Volver a bajar en otra medida…» (solo nativo: la web no lo tiene; solo en fotos de Wallhaven)"},
		{Name: "wallhaven", Steps: both("click btn-download", "n:click hub-nav-wallhaven", "w:click css:#hub-nav [data-sec=wallhaven]")},
		{Name: "wallhaven-resultados", Settle: 2000, Steps: both("click btn-download", "n:click hub-nav-wallhaven", "w:click css:#hub-nav [data-sec=wallhaven]", "click wh-go", "wait 2500")},
		{Name: "wallhaven-filtros", Steps: both("click btn-download", "n:click hub-nav-wallhaven", "w:click css:#hub-nav [data-sec=wallhaven]", "click wh-filters-btn")},
		{Name: "wallhaven-hover", Settle: 2000, Steps: both("click btn-download", "n:click hub-nav-wallhaven", "w:click css:#hub-nav [data-sec=wallhaven]", "click wh-go", "wait 2500", "n:hover ^wh-grid-#2", "w:hover css:#wh-grid > :nth-child(2)")},
	}
}

var settingsSections = []string{"general", "appearance", "music", "downloads", "wallpapers", "accounts", "keys", "home", "usage"}

// d: Configuración, Apariencia, the first run, dialogs, menus, toasts and the tray.
func areaSettings() []*state {
	var out []*state
	for _, sec := range settingsSections {
		out = append(out, &state{Name: "config-" + sec, Steps: both("click btn-settings", "n:click set-nav-"+sec, "w:click css:#settings-nav [data-sec="+sec+"]", "wait 400")})
	}
	out = append(out,
		&state{Name: "config-foco", Steps: both("click btn-settings", "tab 2")},
		&state{Name: "config-hover-nav", Steps: both("click btn-settings", "n:hover set-nav-music", "w:hover css:#settings-nav [data-sec=music]")},
		&state{Name: "primer-arranque-1", FirstRun: true, Settle: 500},
		&state{Name: "primer-arranque-2", FirstRun: true, Settle: 500, Steps: both("click welcome-next")},
		&state{Name: "primer-arranque-3", FirstRun: true, Settle: 500, Steps: both("click welcome-next", "click welcome-next")},
		// at ≤ 900 px the brand's version is gone: the native way there is Configuración › General
		&state{Name: "novedades", Steps: both("n:via click btn-version btn-settings,set-nav-general,set-news", "w:click btn-version")},
		&state{Name: "extension", Steps: both("click btn-settings", "n:click set-nav-general", "w:click css:#settings-nav [data-sec=general]", "click btn-extension"), Note: "«Extensión del navegador…»"},
		&state{Name: "carpeta-de-datos", Steps: both("click btn-settings", "n:click set-nav-general", "w:click css:#settings-nav [data-sec=general]", "click data-dir-move")},
		// three toasts in the stack, the last with an action (native: the probe's bakin::ProbeToasts)
		&state{Name: "aviso", Steps: both("n:act bakin::ProbeToasts", `w:js (async () => { const { toast } = await import('./vendor/glass-midas/components/index.js'); toast('Copia guardada: C:\\Bakin\\copia.zip', { duration: 60000 }); toast('Aleatorio: por álbum.', { duration: 60000 }); toast('Se borró la lista.', { duration: 60000, action: { label: 'Deshacer', onClick: () => {} } }); })()`, "wait 400"), Note: "tres avisos (toasts) abajo, el último con «Deshacer»"},
		&state{Name: "menu-version", Steps: both("n:via right btn-version btn-settings,set-nav-general", "w:right btn-version"), Note: "a ≤ 900 px: Configuración › General, con la versión y «Novedades»"},
		// «Actualizar a 9.9.9»: native from a local feed (BAKIN_UPDATE_URL, like C398); the web's
		// updater is Tauri's (its own endpoints), so its dialog is filled and shown by hand
		&state{Name: "actualizar", Env: map[string]string{"BAKIN_UPDATE_URL": "{{feed}}"}, Steps: both("n:sys update_check_wait", "n:waitfor btn-update", "n:click btn-update",
			`w:js (() => { const $ = (id) => document.getElementById(id); const en = document.documentElement.lang === 'en'; $('update-pill').hidden = false; $('btn-update').textContent = en ? 'Update to 9.9.9' : 'Actualizar a 9.9.9'; $('update-lead').textContent = en ? 'Bakin 9.9.9 is available. What changes:' : 'Bakin 9.9.9 está disponible. Esto cambia:'; $('update-list').innerHTML = '<li>Una prueba</li>'; $('update-progress').hidden = true; $('update-dialog').show(); })()`, "wait 600"),
			Note: "la web: el diálogo armado a mano (su buscador es el de Tauri)"},
		&state{Name: "mover-descargas", Steps: both("click btn-settings", "n:click set-nav-downloads", "w:click css:#settings-nav [data-sec=downloads]", "wait 400",
			"n:click out-dir", "n:key ctrl-a", "n:type - C:/b13/Otra", "n:key enter",
			`w:js (() => { const e = document.getElementById('out-dir'); e.value = 'C:/b13/Otra'; e.dispatchEvent(new Event('change')); })()`, "wait 800"),
			Note: "«¿Mover tus descargas?» al cambiar la carpeta (nunca se confirma)"},
	)
	return out
}
