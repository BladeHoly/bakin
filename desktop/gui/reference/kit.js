// The web half of the kit's comparison: `?hover=<data-id>` / `?focus=<data-id>` force that state
// (see kit.css). A classic script, so the pages open from file:// with no server.
(function () {
  const q = new URLSearchParams(location.search);
  for (const k of ['hover', 'focus']) {
    const id = q.get(k);
    if (!id) continue;
    const el = document.querySelector(`[data-id="${id}"]`);
    if (el) el.classList.add(`x-${k}`);
    else document.title = `missing ${id}`;
  }
})();
