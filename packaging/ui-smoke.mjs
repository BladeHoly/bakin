// UI smoke test: drives Bakin's native window (GPUI) over its test probe and fails on any broken
// view, dialog, budget or error. Run by ui-smoke.ps1 -Native (which builds `bakin --features probe`
// in the `smoke` profile and sets up the test copy: BAKIN_HOME, BAKIN_MUTE=1, the sample library).
// (The web client, which drove the Tauri app over the Chrome DevTools Protocol, went with it in β B3.)
//
//   node ui-smoke.mjs native <work folder> <bakin.exe with the probe>
const [port, seed, exe] = process.argv.slice(2);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const failures = [];
const { execFileSync, spawn } = await import('node:child_process');
const fs = await import('node:fs');

// Budgets (packaging/budgets.json, docs/QA.md › Budgets): each measurement is
// kept for the table printed at the end; over budget fails the check unless
// the budget is warn_only.
const budgets = JSON.parse(fs.readFileSync(new URL('./budgets.json', import.meta.url), 'utf8'));
const measured = [];
function budget(key, value, unit, b = budgets[key]) {  // b: another budget for the key (the native window's)
  if (!b || typeof b !== 'object' || !Number.isFinite(b.max)) {  // a key budgets.json doesn't have (yet): shown, never fails
    measured.push({ key, value, unit, max: '—', state: 'nuevo' });
    return '';
  }
  if (!Number.isFinite(value)) {  // a measurement that failed is never «within budget»
    measured.push({ key, value, unit, max: b.max, state: 'FALLA' });
    return `${key}: no se pudo medir (${value})`;
  }
  const over = value > b.max;
  measured.push({ key, value, unit, max: b.max, state: over ? (b.warn_only ? 'aviso' : 'FALLA') : 'ok' });
  return over && !b.warn_only ? `${key}: ${value} ${unit} (presupuesto: ${b.max} ${unit})` : '';
}
const ps = (script) => execFileSync('powershell.exe', ['-NoProfile', '-Command', script]).toString().trim();

// The user's own Bakin must never start because of the smoke (2026-11-11: the installed app
// opened mid-run, from Explorer, while the copy showed Windows notifications). Every Bakin process
// whose exe isn't a build of this checkout (…\target\…) and wasn't running when the smoke began is
// the user's: the check that was running fails and the run stops. Read-only: nothing of the
// user's is touched, not even the process that started.
// the user's REAL Bakin only (QA C290): the installed app's folder (C:\Bakin, %LOCALAPPDATA%\Programs\Bakin,
// or the uninstall key's InstallLocation); never a test copy: anything under a .claude\worktrees
// checkout or %TEMP% (other agents' copies, update-test) is not the user's
const gpath = await import('node:path');
const gos = await import('node:os');
const norm = (p) => String(p || '').replace(/\//g, '\\').replace(/\\+$/, '').toLowerCase();
function isUserBakin(exePath, installDirs, temp) {
  const p = norm(exePath);
  if (!p) return false;
  if (p.includes('\\.claude\\worktrees\\')) return false;
  if (temp && (p + '\\').startsWith(norm(temp) + '\\')) return false;
  return installDirs.map(norm).filter(Boolean).some((d) => (p + '\\').startsWith(d + '\\'));
}
function installDirs() {
  const dirs = ['C:\\Bakin', gpath.join(process.env.LOCALAPPDATA || '', 'Programs', 'Bakin')];
  try {
    // read-only: the installer's uninstall entries that name Bakin
    const out = execFileSync('powershell.exe', ['-NoProfile', '-Command',
      "@(Get-ItemProperty 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\*','HKLM:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\*','HKLM:\\Software\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\*' -ErrorAction SilentlyContinue | Where-Object { $_.DisplayName -like 'Bakin*' -and $_.InstallLocation } | ForEach-Object { $_.InstallLocation }) -join '|'"]).toString().trim();
    if (out) dirs.push(...out.split('|'));
  } catch { /* no registry: the usual folders */ }
  return dirs;
}
const INSTALL_DIRS = installDirs();
// the classifier's own test, every run: a wrong guard either stops runs for nothing or misses the user's app
{
  const T = 'D:\\Perfil\\AppData\\Local\\Temp';
  const dirs = ['C:\\Bakin', 'D:\\Perfil\\AppData\\Local\\Programs\\Bakin', 'D:\\Apps\\Bakin\\'];
  const cases = [
    ['C:\\Bakin\\bakin-desktop.exe', true],
    ['c:\\bakin\\engine\\bakin-engine.exe', true],
    ['D:\\Perfil\\AppData\\Local\\Programs\\Bakin\\bakin.exe', true],
    ['D:\\Apps\\Bakin\\bakin.exe', true],
    ['C:\\BakinOld\\bakin.exe', false],
    ['D:\\Dev\\Backin\\.claude\\worktrees\\agent-x\\desktop\\target\\smoke\\bakin.exe', false],
    [`${T}\\bakin-update-test-1\\run\\s3\\home\\updates\\bakin-updater-1.exe`, false],
    [`${T}\\bakin-smoke-native-1\\bakin.exe`, false],
    ['D:\\Dev\\Backin\\desktop\\target\\debug\\bakin.exe', false],
    ['', false],
  ];
  const bad = cases.filter(([p, want]) => isUserBakin(p, dirs, T) !== want).map(([p]) => p);
  if (bad.length) { console.log(`FAIL C290: el guardia clasifica mal ${bad.join(' · ')}`); process.exit(1); }
  console.log('ok   C290: el guardia solo reconoce el Bakin instalado (ni worktrees ni %TEMP%)');
}
function userBakins() {
  try {
    const out = execFileSync('powershell.exe', ['-NoProfile', '-Command',
      "@(Get-CimInstance Win32_Process -Filter \"Name LIKE 'bakin%'\" | Where-Object { $_.ExecutablePath } | ForEach-Object { \"$($_.ProcessId)=$($_.ExecutablePath)\" }) -join '|'"]).toString().trim();
    if (!out) return [];
    return out.split('|').map((s) => s.split('=')).filter(([, p]) => isUserBakin(p, INSTALL_DIRS, process.env.TEMP || gos.tmpdir())).map(([id]) => id);
  } catch { return []; }
}
const userBakinsAtStart = new Set(userBakins());
// who started these processes: the parent's name and command line (2026-12-09: the user's Bakin
// started with no arguments during C1030 and nobody knew what launched it)
function launchers(pids) {
  try {
    return execFileSync('powershell.exe', ['-NoProfile', '-Command',
      `@(foreach ($id in @(${pids.map(Number).join(',')})) { $p = Get-CimInstance Win32_Process -Filter "ProcessId=$id"; if (-not $p) { "$($id): ya cerró"; continue }; $q = Get-CimInstance Win32_Process -Filter "ProcessId=$($p.ParentProcessId)"; "$($id): $($p.CommandLine) ← lo abrió $($p.ParentProcessId) $(if ($q) { $q.Name + ' ' + $q.CommandLine } else { '(ya cerró)' })" }) -join ' · '`]).toString().trim();
  } catch (err) { return `no se pudo saber quién lo abrió (${err.message})`; }
}

// every process Bakin runs: the shell and its children (engine, WebView2, tools)
const tree = `
  $exe = '${exe.replace(/'/g, "''")}'
  $all = Get-CimInstance Win32_Process
  $ids = New-Object System.Collections.Generic.List[int]
  foreach ($p in $all | Where-Object { $_.ExecutablePath -eq $exe }) { $ids.Add([int]$p.ProcessId) }
  for ($i = 0; $i -lt $ids.Count; $i++) { foreach ($c in $all | Where-Object { $_.ParentProcessId -eq $ids[$i] }) { $ids.Add([int]$c.ProcessId) } }`;
// MB, counted like the Task Manager (private working set)
const memoryMB = () => Number(ps(`${tree}
  $t = 0; foreach ($id in $ids) { $q = Get-CimInstance Win32_PerfFormattedData_PerfProc_Process -Filter "IDProcess=$id" -ErrorAction SilentlyContinue; if ($q -and $q.Name -notlike 'conhost*') { $t += $q.WorkingSetPrivate } }
  [math]::Round($t / 1MB)`));
// % of the whole machine (like the Task Manager) over a few seconds
const cpuPct = (seconds = 10) => Number(ps(`${tree}
  $cpu = { $s = 0; foreach ($id in $ids) { $p = Get-Process -Id $id -ErrorAction SilentlyContinue; if ($p) { $s += $p.TotalProcessorTime.TotalSeconds } }; $s }
  $a = & $cpu; Start-Sleep ${seconds}; $b = & $cpu
  ([math]::Round(($b - $a) / ${seconds} / [Environment]::ProcessorCount * 100, 2)).ToString([Globalization.CultureInfo]::InvariantCulture)`));
// idle CPU, robust to a one-off burst (QA C610: the mini's C116 read 0.12–0.13 % one run and
// 0.02 % the next on the same build): N back-to-back windows of a few seconds each, in one
// PowerShell call; the median is what counts (a steady regression lifts every window, a single
// burst lifts one), and the whole span's average and every window are kept for the log
const cpuIdle = (seconds = 10, windows = 6) => {
  const raw = ps(`${tree}
  $cpu = { $s = 0; foreach ($id in $ids) { $p = Get-Process -Id $id -ErrorAction SilentlyContinue; if ($p) { $s += $p.TotalProcessorTime.TotalSeconds } }; $s }
  $n = [Environment]::ProcessorCount; $c = [Globalization.CultureInfo]::InvariantCulture
  $t0 = & $cpu; $prev = $t0; $out = @()
  for ($i = 0; $i -lt ${windows}; $i++) { Start-Sleep ${seconds}; $now = & $cpu; $out += ([math]::Round(($now - $prev) / ${seconds} / $n * 100, 3)).ToString($c); $prev = $now }
  $out += ([math]::Round(($prev - $t0) / (${seconds} * ${windows}) / $n * 100, 3)).ToString($c)
  $out -join ' '`).split(/\s+/).map(Number);
  const all = raw.pop();
  const sorted = [...raw].sort((a, b) => a - b);
  const mid = sorted.length >> 1;
  const median = sorted.length % 2 ? sorted[mid] : (sorted[mid - 1] + sorted[mid]) / 2;
  return { median: Math.round(median * 1000) / 1000, all, windows: raw };
};

async function check(name, fn) {
  // SMOKE_ONLY=<regex> (ui-smoke.ps1 -Only): run only the checks whose name matches, an area or one failure
  if (process.env.SMOKE_ONLY && !new RegExp(process.env.SMOKE_ONLY, 'i').test(name)) return;
  try {
    const why = await fn();
    if (why) failures.push(`${name}: ${why}`);
    console.log(`${why ? 'FAIL' : 'ok  '} ${name}${why ? ` — ${why}` : ''}`);
  } catch (err) {
    failures.push(`${name}: ${err.message}`);
    console.log(`FAIL ${name} — ${err.message}`);
  }
  const started = userBakins().filter((p) => !userBakinsAtStart.has(p));
  if (started.length) {
    const why = `el Bakin instalado del usuario arrancó durante «${name}» (${launchers(started)}): la prueba se corta`;
    failures.push(why);
    console.log(`FAIL ${why}`);
    throw new Error(why);
  }
}

// ------------------------------------------------------------------ the native window (PLAN-1.0 A5)
// `node ui-smoke.mjs native <work folder> <bakin.exe built with --features probe>` (ui-smoke.ps1
// -Native, or BAKIN_NATIVE=1): the 1.0's GPUI window, driven over its test probe instead of CDP.
// The `native` client has the shape of js()/engine(): async calls that answer a value or throw.
// The checks keep the names and scenario numbers of docs/QA.md (C175-C177); a screen that moves
// to GPUI brings its checks here the same day (TEST §5). Nothing here touches the user's mouse,
// keyboard or foreground: input goes into the test window only (in-window dispatch, or messages
// posted to its own HWND).
if (port === 'native') {
  const path = await import('node:path');
  const http = await import('node:http');
  const work = seed;
  const at = (process.env.BAKIN_SMOKE_AT || '20,40').split(',');
  let probe = null;  // { port, token, proc, name, launched }

  const request = (method, url, body, headers = {}) => new Promise((resolve, reject) => {
    const data = body === undefined ? null : Buffer.from(JSON.stringify(body));
    const req = http.request({ host: '127.0.0.1', port: probe.port, method, path: url, timeout: 30000,
      headers: { Authorization: `Bearer ${probe.token}`, ...(data ? { 'Content-Type': 'application/json', 'Content-Length': data.length } : {}), ...headers } }, (res) => {
      const chunks = [];
      res.on('data', (c) => chunks.push(c));
      res.on('end', () => resolve({ status: res.statusCode, headers: res.headers, body: Buffer.concat(chunks) }));
    });
    req.on('timeout', () => req.destroy(new Error(`la sonda no respondió en 30 s (${method} ${url})`)));
    req.on('error', reject);
    if (data) req.write(data);
    req.end();
  });
  const call = async (method, url, body) => {
    const r = await request(method, url, body);
    const v = r.headers['content-type']?.startsWith('application/json') ? JSON.parse(r.body.toString('utf8')) : r.body;
    if (r.status !== 200) throw new Error(`${url}: ${r.status} ${v?.error ?? JSON.stringify(v)}`);
    return v;
  };
  const native = {
    tree: () => call('GET', '/tree'),
    state: () => call('GET', '/state'),
    metrics: () => call('GET', '/metrics'),
    action: (name, data) => call('POST', '/action', { name, data }),
    invoke: (id) => call('POST', '/invoke', { id }),
    mouse: (target, kind = 'click', delta) => call('POST', '/mouse', { ...(typeof target === 'string' ? { id: target } : target), kind, delta }),
    keys: (keys) => call('POST', '/keys', { keys }),
    resize: (w, h) => call('POST', '/resize', { w, h }),
    ring: (id) => call('GET', `/ring?id=${encodeURIComponent(id)}`),
    // C1001: what Windows does to the window (minimize, restore, hide, show, maximize, …), never activating it
    window: (op) => call('POST', '/window', { op }),
    // C1003: the pointer Windows shows over a node (hit test + WM_SETCURSOR, read back)
    cursor: (at) => call('GET', typeof at === 'string' ? `/cursor?id=${encodeURIComponent(at)}` : `/cursor?x=${at.x}&y=${at.y}`),
    dpi: (dpi) => call('POST', '/dpi', { dpi }),
    async screenshot(id) {
      const r = await request('GET', `/screenshot${id ? `?id=${encodeURIComponent(id)}` : ''}`);
      if (r.status !== 200) throw new Error(`/screenshot: ${r.status} ${r.body.toString('utf8')}`);
      return { png: r.body, lit: Number(r.headers['x-lit']), method: r.headers['x-method'], size: r.headers['x-size'] };
    },
    // same signature as engine(): the same method list as the shell's engine_call
    engine: async (method, params = {}) => (await call('POST', '/engine', { method, params })).result,
    quit: () => call('POST', '/quit', {}),
  };
  const node = (t, id) => t.nodes.find((n) => n.id === id);
  const text = async (id) => { const n = node(await native.tree(), id); return n?.text ?? n?.label ?? ''; };

  async function launch(name, args, extraEnv = {}) {
    const home = path.join(work, `home-${name}`);
    fs.mkdirSync(home, { recursive: true });
    const file = path.join(home, 'probe.json');
    try { fs.unlinkSync(file); } catch { /* a first launch */ }  // a relaunch never reads the last run's port
    const out = fs.openSync(path.join(work, `${name}-out.txt`), 'a');
    const t0 = Date.now();
    const proc = spawn(exe, [...args, '--at', at[0], at[1], '--size', '1100', '720'], {
      env: { ...process.env, BAKIN_HOME: home, BAKIN_PROBE: '1', BAKIN_MEASURE: '1', BAKIN_NO_ANIM: '1', ...extraEnv },
      stdio: ['ignore', out, out],
    });
    for (let i = 0; i < 300 && !fs.existsSync(file); i++) {
      if (proc.exitCode !== null) throw new Error(`${name}: bakin se cerró al abrir (código ${proc.exitCode})`);
      await sleep(100);
    }
    const p = JSON.parse(fs.readFileSync(file, 'utf8'));
    probe = { port: p.port, token: p.token, proc, name };
    // answers once the window has drawn (started with Windows it stays hidden: no frames to wait for)
    await (args.includes('--background') ? call('POST', '/system', { method: 'app_info' }) : native.state());
    probe.ready = Date.now() - t0;
    return probe;
  }
  // C1048 (the user, 2026-12-09: «Telemetría OFF, ES OFF»): every copy that never turned telemetry
  // on is asked, before it closes, whether anything went through perf's switch, its writer thread
  // ran or logs/perf.jsonl exists; only the copies that turn it on on purpose are exempt
  const telemetryOnPurpose = new Set(['telemetry', 'telemetry-off', 'toggles']);
  const telemetryOffBad = [];
  let telemetryOffAsked = 0;
  async function close() {
    if (!probe) return;
    const { proc } = probe;
    if (!telemetryOnPurpose.has(probe.name) && !process.env.BAKIN_TELEMETRY && proc.exitCode === null) {
      try {
        const p = (await call('GET', '/leaks?only=perf')).perf;
        telemetryOffAsked++;
        const why = [];
        if (p.enabled) why.push('prendida');
        if (p.passed) why.push(`${p.passed} llamadas pasaron la llave`);
        if (p.writer_running) why.push('el hilo bakin-perf corre');
        if (p.file_bytes !== null && p.file_bytes !== undefined) why.push(`logs/perf.jsonl existe (${p.file_bytes} bytes)`);
        if (why.length) telemetryOffBad.push(`${probe.name}: ${why.join(', ')}`);
      } catch { /* a window that went away on its own: the files are looked at at the end */ }
    }
    try { await native.quit(); } catch { /* gone already */ }
    for (let i = 0; i < 50 && proc.exitCode === null; i++) await sleep(100);
    if (proc.exitCode === null) proc.kill();
    probe = null;
  }
  // the 1.0's number when there is one (native_max); 1.0-only budgets stay warn-only until a screen
  const nativeBudget = (key, value, unit) => {
    const b = budgets[key];
    return budget(key, value, unit, b && Number.isFinite(b.native_max) ? { max: b.native_max } : b);
  };
  const widths = [1280, 980, 720];
  // C105's rule, native: nothing cut and nothing past the right edge, at each of DESIGN's widths
  async function widthsProblems(expectedClipped = []) {
    const bad = [];
    for (const w of widths) {
      const r = await native.resize(w, 820);
      if (!r.ok) { bad.push(`${w}: la ventana quedó en ${JSON.stringify(r.viewport)}`); continue; }
      const t = await native.tree();
      const vis = t.nodes.filter((n) => n.visible);
      const clipped = vis.filter((n) => n.clipped).map((n) => n.id);
      const unexpected = clipped.filter((id) => !expectedClipped.includes(id));
      const missed = expectedClipped.filter((id) => vis.some((n) => n.id === id) && !clipped.includes(id));
      const out = vis.filter((n) => n.bounds.x + n.bounds.w > t.window.viewport.w + 1).map((n) => n.id);
      if (unexpected.length) bad.push(`${w}: texto cortado ${unexpected.slice(0, 4).join(', ')}`);
      if (missed.length) bad.push(`${w}: no se detectó el corte de ${missed.join(', ')}`);
      if (out.length) bad.push(`${w}: se sale a lo ancho ${out.slice(0, 4).join(', ')}`);
    }
    return bad.join(' · ');
  }
  const neverForeground = async () => {
    const s = await native.state();
    if (!s.foreground.samples) return 'el vigía del primer plano no corrió';
    if (s.foreground.owned || s.foreground.ours_now) return `la ventana de prueba tuvo el primer plano (${s.foreground.owned} de ${s.foreground.samples} muestras; la primera vez durante ${s.foreground.first_owned_during})`;
    if (s.window.active) return 'la ventana quedó activa';
    return '';
  };
  // C182 (the user's request: in the web app today some controls, the player's sliders among them,
  // show no focus ring): Tab through every stop of the window, once around; at each one the pixels
  // around it must change when :focus-visible goes (the probe's /ring). Sliders included.
  const ringProblems = async () => {
    const t = await native.tree();
    const stops = t.nodes.filter((n) => n.interactive).length;
    if (!stops) return '';
    const bad = [];
    const seen = new Set();
    for (let i = 0; i < stops + 1; i++) {
      const id = (await native.keys('tab')).focused;
      if (!id || seen.has(id)) continue;
      seen.add(id);
      // a disabled control draws no ring (it shouldn't be a stop either: PLAN-1.0 A5 finding 4)
      if (t.nodes.find((n) => n.id === id)?.enabled === false) continue;
      // a stop can go away between Tab and the capture (a toast's «Deshacer» ends on its timer):
      // gone is not «sin anillo» (C510)
      let r;
      try { r = await native.ring(id); } catch (err) {
        if (!(await native.tree()).nodes.some((n) => n.id === id)) continue;
        throw err;
      }
      if (!r.visible) bad.push(`${id} fuera de la vista con el foco`);
      else if (r.changed < 12) bad.push(`${id} sin anillo de foco (${r.changed} px)`);
    }
    if (seen.size < stops) {
      // a stop that went away while Tab walked (a toast's «Deshacer» ends on its timer, C510) is
      // not a missed one: only what is still there and was never reached counts, by name
      const after = new Set((await native.tree()).nodes.filter((n) => n.interactive).map((n) => n.id));
      const missed = t.nodes.filter((n) => n.interactive && !seen.has(n.id) && after.has(n.id)).map((n) => n.id);
      if (missed.length) bad.push(`Tab recorrió ${seen.size} de ${stops}: nunca llegó a ${missed.slice(0, 4).join(', ')}`);
    }
    return bad.slice(0, 8).join(' · ');
  };
  // the pointer (registry::cursor_for): a hand on what you click, the resize arrows on a bar
  const cursorProblems = async () => {
    const t = await native.tree();
    const bad = t.nodes
      .filter((n) => n.interactive && n.enabled && n.visible)
      // C1003: the hand on everything you click or drag, bars included (never the resize arrows);
      // the beam on a field, except the crop frame you drag (an input for its arrow keys)
      .filter((n) => n.cursor !== (n.role === 'input' && !/^(crop|frame)-box$/.test(n.id) ? 'IBeam' : 'PointingHand'))
      .map((n) => `${n.id}: ${n.cursor}`);
    return bad.slice(0, 8).join(' · ');
  };
  const noProblems = async () => {
    const s = await native.state();
    return s.problems.length ? s.problems.slice(0, 5).join(' | ') : '';
  };

  try {
    // the launches aren't checks: SMOKE_ONLY filters checks, never the windows they need
    const open = async (name, args, extraEnv) => {
      try { await launch(name, args, extraEnv); console.log(`ok   nativo: abre ${name} (sonda lista en ${probe.ready} ms)`); } catch (err) {
        failures.push(`nativo: abrir ${name}: ${err.message}`);
        console.log(`FAIL nativo: abrir ${name} — ${err.message}`);
        await close();
      }
    };
    // ---- the main window (empty in α1)
    // «Carpeta espejo…» in a test copy answers this folder without Windows' dialog (C252)
    process.env.BAKIN_FAKE_PICK = path.join(work, 'espejo');
    await open('main', []);
    delete process.env.BAKIN_FAKE_PICK;
    if (probe) {
      await check('C175 nativo: la sonda pide token y 127.0.0.1', async () => {
        const bad = [];
        const none = await request('GET', '/tree', undefined, { Authorization: '' });
        if (none.status !== 401) bad.push(`sin token: ${none.status}`);
        const wrong = await request('GET', '/tree', undefined, { Authorization: `Bearer ${'0'.repeat(64)}` });
        if (wrong.status !== 401) bad.push(`token malo: ${wrong.status}`);
        const host = await request('GET', '/tree', undefined, { Host: 'evil.example' });
        if (host.status !== 403) bad.push(`Host ajeno: ${host.status}`);
        if (!String(none.headers.server || '').startsWith('bakin-probe/')) bad.push(`Server: ${none.headers.server}`);
        return bad.join(' · ');
      });
      await check('C175 nativo: el motor, con la lista del shell', async () => {
        // the same list as the shell's engine_call: never more (C120's «la página no cambia el modo juego»)
        const flip = await native.engine('set_game_mode', { on: true }).then(() => 'aceptado', (e) => String(e.message));
        if (!/403 método no permitido/.test(flip)) return `set_game_mode: ${flip}`;
        const ok = await native.engine('media_settings').then(() => 'respondió', (e) => String(e.message));
        if (!/^\/engine: (503|200)/.test(ok) && ok !== 'respondió') return `media_settings: ${ok}`;
        return '';
      });
      await check('C176 nativo: abre sin robar el foco', neverForeground);
      await check('C176 nativo: la captura no es negra', async () => {
        const s = await native.screenshot();
        fs.writeFileSync(path.join(work, 'main.png'), s.png);
        if (!(s.lit > 0.5)) return `${s.method}: ${Math.round(s.lit * 100)} % con imagen (${s.size})`;
        return '';
      });
      await check('C730 nativo: la copia de prueba crece más allá de los monitores, fuera de todos ellos, sin el foco', async () => {
        // whatever monitors the PC has now (a lone vertical 1080 one too): /resize never clamps
        const r = await native.resize(3400, 2300);
        const shot = await native.screenshot();
        const st = await native.state();
        await native.resize(1100, 720);
        const bad = [];
        if (!r.ok) bad.push(`/resize: ${JSON.stringify(r)}`);
        if (shot.size !== '3400x2300' || !(shot.lit > 0.5)) bad.push(`captura ${shot.size}, ${Math.round(shot.lit * 100)} %`);
        const [dx, dy, dw] = (process.env.BAKIN_SMOKE_DESKTOP || '').split(',').map(Number);
        const b = st.window?.bounds;
        if (Number.isFinite(dw) && b && b.x < dx + dw) bad.push(`a la vista: x ${b.x} (el escritorio termina en ${dx + dw})`);
        if (st.foreground?.owned) bad.push('tomó el foco');
        return bad.join(' · ');
      });
      await check('C176 nativo: presupuestos al abrir', async () => {
        const m = await native.metrics();
        const first = m.measure?.first_frame_ms ?? m.first_frame_ms;
        const bad = [nativeBudget('first_frame_ms', Math.round(first), 'ms')];
        budget('native_probe_ready_ms', probe.ready, 'ms');
        if (m.gpu_specs?.software) console.log('     (GPU por software: WARP)');
        await sleep(3000);
        bad.push(nativeBudget('window_open_mb', memoryMB(), 'MB'));
        return bad.filter(Boolean).join(' · ');
      });
      await check('C177 nativo: sin texto cortado a 1280/980/720 (principal)', () => widthsProblems());
      // ---- the frame (PLAN-1.0 α4 U2–U4): the web's C31–C34, C74, C76, C78, C105 for the window
      const box = (t, id) => node(t, id)?.bounds;
      const mid = (b) => b.x + b.w / 2;
      await native.resize(1280, 840);
      await check('C220 nativo: el marco entero, con nombres, y botones de ventana sin tab', async () => {
        const t = await native.tree();
        const want = ['btn-side', 'btn-version', 'view-music', 'view-photos', 'view-more', 'lib-q', 'btn-download', 'btn-settings',
          'win-min', 'win-max', 'win-close', 'top-drag', 'side-library', 'mv-queue', 'mv-songs', 'mv-deleted', 'btn-new-playlist', 'btn-add-folder', 'lib-title'];
        const missing = want.filter((id) => !node(t, id));
        if (missing.length) return `faltan ${missing.join(', ')}`;
        const views = t.nodes.filter((n) => /^mv-/.test(n.id)).length;
        if (views !== 11) return `la tarjeta Música tiene ${views} vistas (11)`;
        const caps = ['win-min', 'win-max', 'win-close'].filter((id) => node(t, id).tab_index !== null);
        if (caps.length) return `con parada de Tab: ${caps.join(', ')}`;
        const bad = t.nodes.filter((n) => n.interactive && n.visible && (!n.label || Math.min(n.bounds.w, n.bounds.h) < 23.5)).map((n) => n.id);
        return bad.length ? `sin nombre o chicos: ${bad.slice(0, 5).join(', ')}` : '';
      });
      await check('esqueleto nativo: «Todo» con su número de temas, Ctrl B pliega (C31, C32, C890)', async () => {
        let t = await native.tree();
        if (node(t, 'mv-songs')?.label !== 'Todo') return `la primera vista es ${node(t, 'mv-songs')?.label}`;
        // Música says how many beside the title, like the web's «Todo» (C890): the sidebar's number, in words
        const side = (node(t, 'mv-songs')?.text || '').match(/\d+/)?.[0];
        if (!/^\d+ temas?$/.test(node(t, 'lib-count')?.text || '') || (side && !node(t, 'lib-count').text.startsWith(side + ' ')))
          return `«Todo» sin «N temas» al lado: «${node(t, 'lib-count')?.text}» (barra lateral: ${side})`;
        await native.keys('ctrl-b');
        t = await native.tree();
        const r = { w: box(t, 'side-library')?.w, count: node(t, 'lib-count')?.text };
        await native.keys('ctrl-b');
        t = await native.tree();
        r.back = box(t, 'side-library')?.w;
        if (!(r.w <= 60) || !r.count || !(r.back > 200)) return `barra lateral plegada: ${JSON.stringify(r)}`;
        return '';
      });
      await check('barra de arriba nativa: pestañas elegibles, búsqueda centrada (C74)', async () => {
        await native.invoke('view-more');
        let t = await native.tree();
        if (!node(t, 'view-menu-convert')) return 'el «+» no abre «Pestañas arriba»';
        await native.invoke('view-menu-convert');
        t = await native.tree();
        if (!node(t, 'view-menu') || !node(t, 'view-convert')) return 'Convertir no aparece, o el menú se cerró al tildar';
        await native.invoke('view-menu-convert');
        await native.keys('escape');
        t = await native.tree();
        if (node(t, 'view-convert') || node(t, 'view-menu')) return 'Convertir no se fue, o Esc no cerró el menú';
        const off = [];
        const r = await native.resize(1920, 840);
        if (!r.ok) return `no llegó a 1920: ${JSON.stringify(r.viewport)}`;
        for (let i = 0; i < 2; i++) {
          t = await native.tree();
          off.push(Math.round(Math.abs((box(t, 'lib-q').x + box(t, 'btn-download').x + box(t, 'btn-download').w) / 2 - t.window.viewport.w / 2)));
          await native.keys('ctrl-b');
        }
        await native.resize(1280, 840);
        return off.some((o) => o > 4) ? `la búsqueda no está centrada: ${off.join(' / ')} px` : '';
      });
      await check('C814 nativo: el «+» abre «Pestañas arriba» con el foco en su primera opción, como la web', async () => {
        await native.invoke('view-more');
        let focused;
        for (let i = 0; i < 30 && focused !== 'view-menu-downloads'; i++) {
          focused = (await native.state()).focused;
          if (focused !== 'view-menu-downloads') await sleep(100);
        }
        const ok = focused === 'view-menu-downloads';
        await native.keys('escape');
        return ok ? '' : `el foco quedó en ${focused}`;
      });
      await check('C841 nativo: con Descargas de pestaña a 720 la búsqueda no queda en «B…»: se pliega a la lupa y se abre', async () => {
        const bad = [];
        const until = async (f, ms) => { for (let i = 0; i < ms / 100; i++) { const v = await f(); if (v) return v; await sleep(100); } return null; };
        await native.invoke('view-more');
        const had = !!node(await native.tree(), 'view-downloads');
        if (!had) await native.invoke('view-menu-downloads');
        await native.keys('escape');
        try {
          await native.invoke('view-downloads');
          await native.resize(720, 820);
          // one frame measures the room, the next folds
          // whole (C1038: in repose it's as wide as what it says, «Buscar» here) or folded
          const whole = async (b) => { const s = (await native.state()).published?.search; return s && Math.abs(b.w - s.natural) <= 2; };
          const q = await until(async () => { const b = node(await native.tree(), 'lib-q')?.bounds; return b && (b.w <= 41 || await whole(b)) ? b : null; }, 3000);
          if (!q) bad.push(`la búsqueda mide ${node(await native.tree(), 'lib-q')?.bounds?.w} px (ni entera ni plegada: ${JSON.stringify((await native.state()).published?.search)})`);
          else if (q.w <= 41) {
            await native.invoke('lib-q');
            const open = await until(async () => { const t = await native.tree(); const b = node(t, 'lib-q')?.bounds; return b?.w >= 120 ? t : null; }, 3000);
            if (!open) bad.push('la lupa no abre la búsqueda');
            else if (node(open, 'view-downloads')?.visible) bad.push('las pestañas no le dejan lugar');
            await native.keys('escape');
            await native.invoke('lib-title').catch(() => {});
          }
        } finally {
          await native.resize(1280, 840);
          await native.invoke('view-music');
          if (!had) { await native.invoke('view-more'); await native.invoke('view-menu-downloads'); await native.keys('escape'); }
        }
        return bad.join(' · ');
      });
      await check('barra lateral plegada nativa: ☰ sobre la columna, Tags abre la barra (C76)', async () => {
        await native.invoke('view-photos');
        await native.keys('ctrl-b');
        let t = await native.tree();
        const r = { off: Math.round(Math.abs(mid(box(t, 'btn-side')) - mid(box(t, 'side-library')))), fold: !!node(t, 'tags-fold') };
        if (r.fold) await native.invoke('tags-fold');
        t = await native.tree();
        r.open = box(t, 'side-library')?.w > 200;
        await native.invoke('view-music');
        if (r.off > 3 || !r.fold || !r.open) return JSON.stringify(r);
        return '';
      });
      await check('barra de arriba nativa pareja a cualquier ancho (C78)', async () => {
        const bad = [];
        for (const w of [1600, 1366, 1000, 760, 520]) {
          const r = await native.resize(w, 760);
          const t = await native.tree();
          const vw = t.window.viewport.w;
          const ids = ['view', 'view-more', 'lib-q', 'btn-download', 'btn-settings', 'win-min', 'win-max', 'win-close'].filter((id) => node(t, id));
          const boxes = ids.map((id) => box(t, id));
          const heights = [...new Set(boxes.map((b) => Math.round(b.h)))];
          const overlaps = [];
          for (let i = 1; i < boxes.length; i++) if (boxes[i].x < boxes[i - 1].x + boxes[i - 1].w - 1) overlaps.push(`${ids[i - 1]}/${ids[i]}`);
          const out = boxes.filter((b) => b.x + b.w > vw + 1 || b.w < 20).length;
          if (!r.ok) bad.push(`${w}: la ventana quedó en ${JSON.stringify(r.viewport)}`);
          if (heights.length > 1) bad.push(`${w}px: alturas ${heights.join('/')}`);
          if (overlaps.length || out) bad.push(`${w}px: se pisan ${overlaps.join(', ')}${out ? ` / afuera o aplastados: ${out}` : ''}`);
          if (!node(t, 'btn-settings')) bad.push(`${w}px: sin ⚙`);
          if (vw <= 900 && !node(t, 'lib-count')) bad.push(`${w}px: sin el número de temas en el título`);
          if ((vw > 640) !== !!node(t, 'view-more')) bad.push(`${w}px: el «+» ${node(t, 'view-more') ? 'sobra' : 'falta'}`);
        }
        await native.resize(1280, 840);
        return bad.join(' · ');
      });
      await check('esqueleto nativo: ventana angosta, cajón y «Descargar» (C33, C34)', async () => {
        const bad = [];
        for (const [w, h] of [[1080, 1000], [864, 1000], [560, 1000]]) {
          const r = await native.resize(w, h);
          let t = await native.tree();
          const vw = t.window.viewport.w;
          const out = t.nodes.filter((n) => n.visible && n.bounds.x + n.bounds.w > vw + 1).map((n) => n.id);
          if (!r.ok) bad.push(`${w}×${h}: quedó en ${JSON.stringify(r.viewport)}`);
          if (out.length) bad.push(`${w}×${h}: se sale ${out.slice(0, 3).join(', ')}`);
          if (!(box(t, 'lib-q')?.w >= 40)) bad.push(`${w}×${h}: búsqueda de ${box(t, 'lib-q')?.w} px`);
          if (vw <= 900) {
            if (node(t, 'side-library')) bad.push(`${w}: la barra lateral no es un cajón`);
            await native.keys('ctrl-b');
            t = await native.tree();
            const s = box(t, 'side-library');
            if (!(s && s.x >= -1 && s.w > 200)) bad.push(`${w}: el cajón no abre (${JSON.stringify(s)})`);
            await native.keys('escape');
            if (node(await native.tree(), 'side-library')) bad.push(`${w}: Esc no cierra el cajón`);
          }
        }
        await native.resize(1280, 840);
        await native.keys('ctrl-d');
        let s = await native.state();
        if (s.dialogs.join() !== 'hub') bad.push(`Ctrl D: ${JSON.stringify(s.dialogs)}`);
        await native.keys('escape');
        s = await native.state();
        if (s.dialogs.length) bad.push(`Esc no cerró ${s.dialogs.join()}`);
        await native.keys('ctrl-k');
        if ((await native.state()).focused !== 'lib-q') bad.push('Ctrl K no enfoca la búsqueda');
        return bad.join(' · ');
      });
      await check('anchos nativos: nada se sale ni queda chico para clickear, con el cajón (C105)', async () => {
        const bad = [];
        for (const w of widths) {
          await native.resize(w, 820);
          for (const drawer of [false, true]) {
            if (drawer) { if (w > 900) continue; await native.keys('ctrl-b'); }
            const t = await native.tree();
            const vw = t.window.viewport.w;
            for (const n of t.nodes.filter((n) => n.visible)) {
              if (n.bounds.x + n.bounds.w > vw + 1) bad.push(`${w}${drawer ? ' cajón' : ''}: ${n.id} se sale`);
              if (n.interactive && Math.min(n.bounds.w, n.bounds.h) < 23.5) bad.push(`${w}: ${n.id} chico`);
              if (n.clipped) bad.push(`${w}: ${n.id} cortado`);
            }
            if (drawer) await native.keys('escape');
          }
        }
        await native.resize(1100, 720);
        return bad.slice(0, 6).join(' · ');
      });
      await check('C221 nativo: recuerda vista, lateral y lugar (ui-state.json)', async () => {
        await native.invoke('view-photos');
        await native.keys('ctrl-b');
        await sleep(900);  // the store writes 400 ms after the last change
        const file = path.join(work, 'home-main', 'ui-state.json');
        let v = {};
        try { v = JSON.parse(fs.readFileSync(file, 'utf8')).values || {}; } catch (e) { return `no se pudo leer ui-state.json: ${e.message}`; }
        await native.keys('ctrl-b');
        await native.invoke('view-music');
        if (v.view !== 'photos' || v.side !== 'collapsed' || !/^-?\d+,-?\d+,\d+,\d+/.test(v['win.main'] || '')) return JSON.stringify(v);
        return '';
      });
      await check('C182 nativo: cada parada de Tab muestra el anillo de foco (principal)', ringProblems);
      await check('C176 nativo: nunca tuvo el primer plano (principal)', neverForeground);
      await check('nativo: sin pánicos ni errores (principal)', noProblems);
      // ---- Música (PLAN-1.0 α4 U5–U10, U12): the web's music checks with their numbers, on the
      // sample library (5214 generated songs) and the sample player (no sound, no file)
      const mus = async () => (await native.state()).published?.music ?? {};
      const until = async (f, ms = 3000) => {
        for (let i = 0; i < ms / 100; i++) { const v = await f(); if (v) return v; await sleep(100); }
        return null;
      };
      const rowNodes = (t) => t.nodes.filter((n) => /^row-s\d+$/.test(n.id));
      await native.resize(1280, 840);
      await native.invoke('mv-songs');
      await check('C112 nativo: listas vacías dicen la verdad (Cola sin nada, búsqueda sin resultado)', async () => {
        const bad = [];
        await native.invoke('mv-queue');
        let t = await native.tree();
        if (node(t, 'lib-empty')?.label !== 'La cola está vacía') bad.push(`Cola: «${node(t, 'lib-empty')?.label}»`);
        if (node(t, 'mus-play') || node(t, 'mus-shuffle')) bad.push('Cola vacía con «Reproducir»/«Aleatorio» sueltos');
        await native.invoke('mv-songs');
        // C82: a search with no result offers the download
        await native.invoke('lib-q');
        await native.keys('z z z q');
        await sleep(500);
        t = await native.tree();
        const web = node(t, 'lib-empty-web');
        if (!web || web.label !== 'Buscar «zzzq» para bajar') bad.push(`C82: ${JSON.stringify(web?.label)}`);
        if (node(t, 'list-head') || node(t, 'mus-shuffle')) bad.push('búsqueda vacía con encabezado o «Aleatorio» sueltos');
        await native.keys('escape');
        await sleep(400);
        return bad.join(' · ');
      });
      await check('C6 nativo: un clic en un tema lo reproduce, su fila queda marcada, «siguiente» sigue', async () => {
        const m = await mus();
        if (m.rows !== 5214) return `la lista tiene ${m.rows} temas (5214 de muestra)`;
        const t = await native.tree();
        const rows = rowNodes(t);
        if (rows.length < 5 || rows.length > 80) return `${rows.length} filas dibujadas (virtual: solo las de la vista)`;
        await native.invoke(rows[2].id);
        const p = await until(async () => { const x = await mus(); return x.player?.id === rows[2].id.slice(4) && x.player.playing ? x : null; });
        if (!p) return `no arrancó: ${JSON.stringify((await mus()).player)}`;
        if (p.player.count !== 5214 || p.player.pos !== 2) return `la cola no es la lista entera desde ese tema: ${JSON.stringify(p.player)}`;
        if (!node(await native.tree(), 'player')) return 'no aparece la barra del reproductor';
        await native.mouse('player-next', 'right');  // right click: the next song
        const n = await until(async () => ((await mus()).player?.pos === 3 ? true : null));
        if (!n) return `«siguiente» no cambió de tema: ${JSON.stringify((await mus()).player)}`;
        return '';
      });
      await check('C923 nativo: la barra del reproductor muestra la portada aunque la lista no tenga el tema', async () => {
        await native.invoke('mv-favorites');
        const m = await until(async () => { const x = await mus(); return x.kind === 'Songs' && x.rows > 0 && x.rows < 5214 ? x : null; });
        if (!m) return `Favoritas no cargó: ${(await mus()).rows}`;
        const id = m.player?.id ?? '';
        const n = Number(id.replace(/^s/, ''));
        if (n % 16 === 0) return `el tema que suena (${id}) es favorito: la prueba no prueba nada`;
        const cover = n % 9 !== 5;  // the sample songs without a cover
        if (m.player?.cover !== cover) return `${id}: portada ${m.player?.cover} (esperaba ${cover})`;
        return '';
      });
      await check('C922 nativo: la Cola muestra las portadas y la duración y la ✕ en columna', async () => {
        const bad = [];
        await native.invoke('mv-queue');
        const q = await until(async () => { const x = await mus(); return x.kind === 'Queue' && x.rows > 5 ? x : null; });
        if (!q) return `Cola: ${(await mus()).kind} con ${(await mus()).rows}`;
        if (q.covers < q.rows * 0.8) bad.push(`${q.covers} portadas en ${q.rows} temas`);
        await sleep(200);
        const t = await native.tree();
        const list = node(t, 'queue-list')?.bounds;
        const rows = t.nodes.filter((n) => /^queue-row-\d+$/.test(n.id) && n.visible);
        if (rows.length < 5) bad.push(`${rows.length} filas`);
        const rights = new Set(rows.map((n) => Math.round(n.bounds.x + n.bounds.w)));
        if (rights.size !== 1) bad.push(`filas que terminan en ${[...rights].join(', ')} px`);
        if (list && rows[0] && rows[0].bounds.w < list.w - 40) bad.push(`fila de ${Math.round(rows[0].bounds.w)} px en una lista de ${Math.round(list.w)}`);
        const pics = rows.filter((n) => /^Portada/.test(node(t, `${n.id}-cover`)?.label || ''));
        if (pics.length < rows.length / 2) bad.push(`${pics.length} de ${rows.length} filas con portada`);
        await native.invoke('mv-songs');
        return bad.join(' · ');
      });
      await check('reproductor nativo: ⏮/⏭ = ±10 s, ▶/⏸, 🔁, silencio (C24)', async () => {
        const bad = [];
        const t0 = (await mus()).player.time;
        await native.invoke('player-next');  // a click: +10 s
        const t1 = await until(async () => { const x = (await mus()).player.time; return x >= t0 + 9.5 ? x : null; });
        if (t1 === null) bad.push(`⏭ no adelantó 10 s (${t0} → ${(await mus()).player.time})`);
        await native.invoke('player-prev');
        if (!(await until(async () => ((await mus()).player.time <= (t1 ?? 0) - 9.5 ? true : null)))) bad.push('⏮ no atrasó 10 s');
        await native.invoke('player-play');
        if (!(await until(async () => ((await mus()).player.playing === false ? true : null)))) bad.push('▶/⏸ no pausó');
        await native.keys('space');
        if (!(await until(async () => ((await mus()).player.playing ? true : null)))) bad.push('Espacio no siguió');
        await native.invoke('player-repeat');
        if ((await mus()).player.repeat !== 'all') bad.push(`🔁 quedó en ${(await mus()).player.repeat}`);
        await native.invoke('player-repeat');
        await native.invoke('player-repeat');
        await native.invoke('player-mute');
        if (!(await mus()).player.muted) bad.push('no silenció');
        await native.keys('m');
        if ((await mus()).player.muted) bad.push('M no quitó el silencio');
        return bad.join(' · ');
      });
      await check('C35 nativo: clic derecho en ⤨ elige el tipo y lo enciende', async () => {
        await native.mouse('player-shuffle', 'right');
        const t = await native.tree();
        for (const k of ['random', 'smart', 'album', 'artist']) if (!node(t, `shuffle-${k}`)) return `falta shuffle-${k}`;
        await native.invoke('shuffle-album');
        const m = await mus();
        if (!m.player.shuffle || m.player.kind !== 'album') return JSON.stringify(m.player);
        if (!m.toasts.includes('Aleatorio: por álbum.')) return `sin el aviso: ${JSON.stringify(m.toasts)}`;
        await native.invoke('player-shuffle');  // off again
        return '';
      });
      await check('C59 nativo: el ♥ de la fila marca favorita y no reproduce', async () => {
        const before = (await mus()).player.id;
        const rows = rowNodes(await native.tree());
        const r = rows.find((x) => x.id !== `row-${before}`);
        await native.invoke(`${r.id}-fav`);
        await sleep(200);
        const after = await mus();
        if (after.player.id !== before) return `el ♥ hizo sonar otro tema (${after.player.id})`;
        await native.invoke(`${r.id}-fav`);  // back as it was
        return '';
      });
      await check('C73/C109 nativo: los encabezados ordenan en los dos sentidos (▲/▼)', async () => {
        const bad = [];
        if ((await mus()).sort !== null) bad.push('«Todo» no arranca por más recientes');
        await native.invoke('list-head-title');
        if ((await mus()).sort !== 'title') bad.push(`primer clic: ${(await mus()).sort}`);
        await native.invoke('list-head-title');
        if ((await mus()).sort !== 'title_desc') bad.push(`segundo clic: ${(await mus()).sort}`);
        await native.invoke('list-head-added');
        if ((await mus()).sort !== 'new') bad.push(`Agregada: ${(await mus()).sort}`);
        return bad.join(' · ');
      });
      await check('C69 nativo: 5214 temas, la rueda llega al final sin cortarse', async () => {
        const last = (await mus()).last;
        for (let i = 0; i < 60; i++) await native.mouse('lib-grid', 'wheel', -12000);
        const t = await until(async () => { const x = await native.tree(); return node(x, `row-${last}`)?.visible ? x : null; }, 4000);
        if (!t) return `el último tema (${last}) no apareció tras 60 vueltas de rueda`;
        const rows = rowNodes(t).length;
        if (rows > 80) return `${rows} filas dibujadas (virtual)`;
        return '';
      });
      await check('C924 nativo: con la lista bajada, el encabezado (Título, Artista…, el orden) sigue arriba', async () => {
        // C69 left the list at its end
        const t = await native.tree();
        const grid = node(t, 'lib-grid')?.bounds, head = node(t, 'list-head');
        if (!grid || !head) return `sin ${grid ? 'list-head' : 'lib-grid'}`;
        if (!head.visible || Math.abs(head.bounds.y - grid.y) > 2) return `el encabezado está en y=${head.bounds.y} (la lista empieza en ${grid.y}), visible ${head.visible}`;
        const rows = rowNodes(t).filter((n) => n.visible && n.bounds.y + n.bounds.h > head.bounds.y + head.bounds.h + 1);
        if (!rows.length) return 'sin filas debajo del encabezado';
        if (!node(t, 'list-head-title')?.visible) return 'sin «Título» a la vista';
        return '';
      });
      await check('C925 nativo: «Escuchadas hace poco» dice cuándo se escuchó y no son todas las escuchadas', async () => {
        await native.invoke('mv-recent');
        const m = await until(async () => { const x = await mus(); return x.kind === 'Songs' && x.title !== 'Todo' && x.rows > 0 && x.rows < 5214 ? x : null; });
        const bad = [];
        if (!m) return `no cargó: ${(await mus()).rows}`;
        if (m.rows > 100) bad.push(`${m.rows} temas (las últimas 100)`);
        const label = node(await native.tree(), 'list-head-added')?.label || '';
        if (!/escuchada/i.test(label)) bad.push(`la columna dice «${label}»`);
        await native.invoke('mv-songs');
        await until(async () => ((await mus()).rows === 5214 ? 1 : null));
        return bad.join(' · ');
      });
      await check('C926 nativo: a 980 px con la barra lateral el título tiene lugar (las columnas van por el ancho de la lista)', async () => {
        const was = (await native.state()).window.bounds;
        const bad = [];
        await native.resize(980, 720);
        await sleep(400);
        const t = await native.tree();
        const title = node(t, 'list-head-title')?.bounds, grid = node(t, 'lib-grid')?.bounds;
        if (!title || !grid) bad.push('sin encabezado');
        else if (title.w < grid.w * 0.3) bad.push(`«Título» mide ${Math.round(title.w)} px de ${Math.round(grid.w)}`);
        if (node(t, 'list-head-added')?.visible) bad.push('«Agregada» sigue a 980 px');
        if (!node(t, 'list-head-format')?.visible) bad.push('sin «Formato»');
        await native.resize(Math.round(was.w), Math.round(was.h));
        await sleep(300);
        return bad.join(' · ');
      });
      // the user's library next to the web: the list ended 16 px above the card's edge, a row cut
      // in half over a strip of empty card; the web's runs to the player (C894)
      await check('C894 nativo: la lista llega al borde de la tarjeta y el último tema queda entero', async () => {
        const last = (await mus()).last;
        const bad = [];
        const edge = (t, w, what) => {
          const card = node(t, 'lib-card')?.bounds, grid = node(t, what)?.bounds;
          if (!card || !grid) return bad.push(`${w}: sin ${what}`);
          const gap = card.y + card.h - (grid.y + grid.h);
          if (gap < 0 || gap > 4) bad.push(`${w}: ${what} termina ${gap.toFixed(1)} px antes del borde (0–4)`);
        };
        for (const w of [720, 980, 1280, 1920]) {
          const r = await native.resize(w, 820);
          if (!r.ok) { bad.push(`${w}: la ventana quedó en ${JSON.stringify(r.viewport)}`); continue; }
          for (let i = 0; i < 8; i++) await native.mouse('lib-grid', 'wheel', 12000);
          edge(await native.tree(), w, 'lib-grid');
          for (let i = 0; i < 60; i++) await native.mouse('lib-grid', 'wheel', -12000);
          const t = await until(async () => { const x = await native.tree(); return node(x, `row-${last}`)?.visible ? x : null; }, 4000);
          if (!t) { bad.push(`${w}: el último tema no apareció`); continue; }
          const card = node(t, 'lib-card').bounds, row = node(t, `row-${last}`).bounds;
          const under = card.y + card.h - (row.y + row.h);
          if (under < 12) bad.push(`${w}: el último tema queda a ${under.toFixed(1)} px del borde (≥ 12: entero, con el margen de la tarjeta)`);
        }
        // the cards of Artistas run to the edge too
        await native.invoke('mv-artists');
        await until(async () => node(await native.tree(), 'group-0'), 4000);
        edge(await native.tree(), 1280, 'lib-groups');
        await native.invoke('mv-songs');
        await until(async () => rowNodes(await native.tree()).length, 4000);
        await native.resize(1100, 720);
        for (let i = 0; i < 60; i++) await native.mouse('lib-grid', 'wheel', -12000);
        await until(async () => node(await native.tree(), `row-${last}`)?.visible, 4000);
        return bad.join(' · ');
      });
      await check('C81 nativo: un cambio relee la lista en su lugar (no vuelve arriba)', async () => {
        const t = await native.tree();
        // a row whole inside the list (one cut at its top edge can't be clicked)
        const grid = node(t, 'lib-grid').bounds;
        const top = rowNodes(t).filter((n) => n.visible && n.bounds.y >= grid.y).sort((a, b) => a.bounds.y - b.bounds.y)[0];
        const reads = (await mus()).reads;
        await native.invoke(`${top.id}-fav`);
        await sleep(300);
        const t2 = await native.tree();
        const top2 = rowNodes(t2).filter((n) => n.visible && n.bounds.y >= grid.y).sort((a, b) => a.bounds.y - b.bounds.y)[0];
        await native.invoke(`${top.id}-fav`);
        if ((await mus()).reads <= reads) return 'no se releyó';
        if (top2?.id !== top.id) return `saltó: ${top.id} → ${top2?.id}`;
        return '';
      });
      await check('C110 nativo: el tick elige sin reproducir; Ctrl A, Esc, Supr pregunta', async () => {
        const bad = [];
        await native.invoke('mv-favorites');
        await native.invoke('mv-songs');
        const playing = (await mus()).player.id;
        const rows = rowNodes(await native.tree());
        await native.invoke(`${rows[1].id}-tick`);
        let m = await mus();
        if (!m.selecting || m.selected !== 1) bad.push(`tick: ${m.selected}`);
        if (m.player.id !== playing) bad.push('el tick reprodujo');
        const t = await native.tree();
        for (const id of ['selbar', 'sel-play', 'sel-queue', 'sel-addpl', 'sel-fav', 'sel-tag', 'sel-more']) if (!node(t, id)) bad.push(`falta ${id}`);
        await native.keys('ctrl-a');
        m = await mus();
        if (m.selected !== 5214) bad.push(`Ctrl A: ${m.selected}`);
        await native.keys('escape');
        if ((await mus()).selecting) bad.push('Esc no salió');
        await native.invoke(`${rows[3].id}-tick`);
        await native.keys('delete');
        m = await mus();
        if (m.dialog !== 'dlg-delete') bad.push(`Supr: ${m.dialog}`);
        await native.keys('escape');
        await sleep(200);
        if ((await mus()).dialog) bad.push('Esc no cerró «¿Eliminar?»');
        await native.keys('escape');
        return bad.join(' · ');
      });
      // C630–C634 (B13, Música 1:1 with the web): what the review found
      await check('C630 nativo: Música como la web (barra de selección, acciones, barras de scroll, Cola, ✕ de la búsqueda, Estadísticas)', async () => {
        const bad = [];
        await native.resize(1280, 840);
        await native.invoke('mv-songs');
        let t = await native.tree();
        // C631: the list's own scrollbar right of the card, the sidebar's when it doesn't fit
        if (!node(t, 'content-bar')) bad.push('C631: sin la barra de scroll de la lista');
        // C632: Cola's number in the sidebar is the player's queue from the song playing on
        const m0 = await mus();
        if (m0.player?.count && m0.side_queue !== m0.player.count - m0.player.pos) bad.push(`C632: Cola dice ${m0.side_queue} (la cola tiene ${m0.player.count - m0.player.pos})`);
        // C630: selecting keeps the card's actions (only ☑ goes); «Eliminar» and «Listo» in sight
        const rows = rowNodes(t);
        await native.invoke(`${rows[1].id}-tick`);
        t = await native.tree();
        for (const id of ['mus-play', 'mus-more', 'sel-delete', 'sel-done', 'sel-more']) if (!node(t, id)) bad.push(`C630: falta ${id}`);
        if (node(t, 'btn-select')) bad.push('C630: ☑ sigue a la vista eligiendo');
        await native.invoke('sel-more');
        t = await native.tree();
        if (!node(t, 'sel-convert')) bad.push('C630: el ⋯ de la selección no tiene «Convertir…»');
        if (node(t, 'sel-menu') && node(t, 'sel-done') && node(t, 'sel-menu').bounds.x > node(t, 'sel-done').bounds.x) bad.push('C630: el menú no sale bajo su ⋯');
        await native.keys('escape');
        await native.invoke('sel-done');
        if ((await mus()).selecting) bad.push('C630: «Listo» no terminó la selección');
        // C633: the search box's ✕ while it has text, and it empties it
        await native.invoke('lib-q');
        await native.keys('z z');
        await sleep(300);
        if (!node(await native.tree(), 'lib-q-clear')) bad.push('C633: sin ✕ en la búsqueda');
        else {
          await native.invoke('lib-q-clear');
          await sleep(500);
          if (node(await native.tree(), 'lib-q-clear') || (await mus()).title?.startsWith('Resultados')) bad.push('C633: ✕ no vació la búsqueda');
        }
        await native.keys('escape');
        // C634: Estadísticas' period is one track, the four the same width
        await native.invoke('mv-stats');
        await sleep(300);
        t = await native.tree();
        const w = ['week', 'month', 'year', 'all'].map((k) => node(t, `st-span-${k}`)?.bounds.w ?? 0);
        if (Math.max(...w) - Math.min(...w) > 1.5 || Math.min(...w) < 100) bad.push(`C634: los períodos miden ${w.map(Math.round).join('/')}`);
        await native.invoke('mv-songs');
        // C631: a short window scrolls the sidebar with its bar
        await native.resize(1280, 600);
        await sleep(300);
        if (!node(await native.tree(), 'side-scroll-bar')) bad.push('C631: la barra lateral no muestra su barra de scroll a 600 px');
        await native.resize(1280, 840);
        return bad.join(' · ');
      });
      await check('C38 nativo: cambiar de lista rápido muestra siempre la última', async () => {
        const bad = [];
        for (const seq of [['mv-favorites', 'mv-top', 'mv-songs'], ['mv-never', 'mv-artists'], ['pl-pl-run', 'mv-added', 'mix-daily']]) {
          for (const id of seq) await native.invoke(id);
          await sleep(150);
          const m = await mus();
          const t = await native.tree();
          const want = node(t, seq.at(-1))?.label?.replace(/\s+\d+$/, '');
          if (!m.title || (want && !m.title.startsWith(want))) bad.push(`${seq.join('→')}: «${m.title}» (esperaba «${want}»)`);
        }
        await native.invoke('mv-songs');
        return bad.join(' · ');
      });
      await check('vistas de música nativo: Artistas → un artista → «▶ Reproducir» (C8)', async () => {
        await native.invoke('mv-artists');
        let t = await native.tree();
        if (!node(t, 'group-0')) return 'Artistas no mostró tarjetas';
        await native.invoke('group-0');
        t = await native.tree();
        if (!node(t, 'lib-back')) return 'falta «← Artistas»';
        const m = await mus();
        if (m.rows < 1) return 'el artista no tiene temas';
        await native.invoke('mus-play');
        const p = await until(async () => { const x = await mus(); return x.player.count === m.rows && x.player.playing ? x : null; });
        if (!p) return `«Reproducir» no cargó los ${m.rows} temas del artista: ${JSON.stringify((await mus()).player)}`;
        await native.invoke('lib-back');
        if ((await mus()).title !== 'Artistas') return `«←» volvió a «${(await mus()).title}»`;
        for (const v of ['albums', 'stats', 'top', 'recent', 'never', 'added', 'favorites', 'queue']) {
          await native.invoke(`mv-${v}`);
          const x = await mus();
          if (!x.title) return `${v}: sin título`;
        }
        await native.invoke('mv-songs');
        return '';
      });
      await check('C1003 nativo: el puntero de Windows sobre la barra de progreso y la del volumen es la mano', async () => {
        // the user's «barras»: hovered through the probe, the pointer read back from the window
        const bad = [];
        // the bar is there once something plays (the checks before leave a queue; alone, ▶ first)
        if (!node(await native.tree(), 'player-seek')?.visible) {
          await native.invoke('mv-songs');
          await native.invoke('mus-play');
          for (let i = 0; i < 40 && !node(await native.tree(), 'player-seek')?.visible; i++) await sleep(100);
        }
        for (const id of ['player-seek', 'player-volume']) {
          if (!node(await native.tree(), id)?.visible) { bad.push(`${id} no se ve`); continue; }
          const c = await native.cursor(id);
          if (c.cursor !== 'PointingHand') bad.push(`${id}: ${c.cursor} (hit ${c.hit}, registro ${c.registered})`);
        }
        return bad.join(' · ');
      });
      await check('C94 nativo: «Repetir un tramo» con clic derecho y la letra que hace lugar', async () => {
        const bad = [];
        await native.mouse('player-seek', 'right');
        let t = await native.tree();
        if (!node(t, 'ab-a')) bad.push('el clic derecho en la barra no abrió «Repetir un tramo»');
        else {
          await native.invoke('ab-a');
          if ((await mus()).player.ab_from === null) bad.push('A no quedó marcada');
          await native.mouse('player-seek', 'right');
          t = await native.tree();
          if (!node(t, 'ab-off')) bad.push('falta «Quitar la repetición»');
          else await native.invoke('ab-off');
        }
        const w0 = node(await native.tree(), 'lib-grid')?.bounds.w;
        await native.invoke('player-lyrics');
        t = await native.tree();
        if (!node(t, 'lyrics')) bad.push('no se abrió la letra');
        const w1 = node(t, 'lib-grid')?.bounds.w;
        if (!(w1 < w0 - 200)) bad.push(`la lista no le hizo lugar (${w0} → ${w1})`);
        await native.invoke('lyrics-close');
        return bad.join(' · ');
      });
      await check('nativo: los diálogos de Música (playlist, temporizador) y Esc', async () => {
        const bad = [];
        await native.invoke('btn-new-playlist');
        let m = await mus();
        if (m.dialog !== 'dlg-playlist') bad.push(`«+» de Playlists abrió ${m.dialog}`);
        await native.invoke('pd-kind-smart');
        await sleep(600);
        const t = await native.tree();
        if (!/cumple/.test(node(t, 'pd-preview')?.text ?? '')) bad.push(`sin la cuenta en vivo: ${node(t, 'pd-preview')?.text}`);
        await native.keys('escape');
        if ((await mus()).dialog) bad.push('Esc no cerró la playlist');
        await native.invoke('player-timer');
        await native.invoke('timer-end');
        if (!node(await native.tree(), 'player')) bad.push('sin barra');
        await native.invoke('timer-off');
        await native.keys('escape');
        if ((await mus()).dialog) bad.push('Esc no cerró el temporizador');
        return bad.join(' · ');
      });
      await check('C846 nativo: el temporizador abierto a 1920 no cierra la app (la web se cerró ahí)', async () => {
        const bad = [];
        try {
          const r = await native.resize(1920, 1040);
          if (!r.ok) bad.push(`no llegó a 1920: ${JSON.stringify(r.viewport)}`);
          // the player's ⏲ shows with a song (alone with SMOKE_ONLY: start the list)
          if (!node(await native.tree(), 'player-timer')) { await native.invoke('mv-songs'); await native.invoke('mus-play'); }
          await until(async () => (node(await native.tree(), 'player-timer') ? true : null));
          await native.invoke('player-timer');
          for (const v of ['15', '30', '60', 'end', 'off']) await native.invoke(`timer-${v}`);
          await sleep(1500);
          await native.resize(1280, 840);
          await native.resize(1920, 1040);
          const t = await native.tree();
          if (!node(t, 'dlg-timer')) bad.push('el temporizador se cerró solo');
          if (probe.proc.exitCode !== null) bad.push(`bakin se cerró (código ${probe.proc.exitCode})`);
          await native.keys('escape');
        } finally {
          if (probe?.proc.exitCode === null) await native.resize(1280, 840);
        }
        return bad.join(' · ');
      });
      await check('C90 nativo: las entradas al catálogo desde Música abren «Descargar» en «Buscar música»', async () => {
        const bad = [];
        await native.invoke('mv-songs');
        await native.invoke('lib-q');
        await native.keys('z z z q');
        await sleep(500);
        if (!node(await native.tree(), 'lib-empty-web')) return 'una búsqueda sin resultado no ofrece bajarlo';
        await native.invoke('lib-empty-web');
        const s = await native.state();
        if (!s.dialogs.includes('hub')) bad.push(`«Buscar «zzzq» para bajar» abrió ${JSON.stringify(s.dialogs)}`);
        const log = s.published?.main?.log ?? [];
        if (!log.some((l) => /abre Descargar/.test(l))) bad.push('no abrió «Descargar»');
        if (!log.some((l) => /abre Descargar.*zzzq/.test(l))) bad.push('sin la búsqueda en «Descargar»');
        await native.keys('escape');
        await native.invoke('lib-q');
        await native.keys('escape');
        await sleep(400);
        return bad.join(' · ');
      });
      await check('C103 nativo: Música accesible (nombres, tamaño, Tab, un modal, Esc)', async () => {
        const bad = [];
        await native.invoke('mv-songs');
        let t = await native.tree();
        const inter = t.nodes.filter((n) => n.interactive && n.visible && n.enabled);
        const seen = new Set();
        for (const n of inter) {
          if (!n.label || !n.label.trim()) bad.push(`${n.id} sin nombre`);
          if (n.tab_index === null) bad.push(`${n.id} sin tab_index`);
          if (Math.min(n.bounds.w, n.bounds.h) < 24) bad.push(`${n.id} chico (${n.bounds.w}×${n.bounds.h})`);
          if (seen.has(n.id)) bad.push(`${n.id} repetido`);
          seen.add(n.id);
        }
        // a modal: one at a time, Tab stays inside it, Esc closes it
        const rows = rowNodes(t);
        await native.invoke(`${rows[1].id}-tick`);
        await native.keys('delete');
        let s = await native.state();
        if (s.dialogs.length !== 1) bad.push(`modales abiertos: ${JSON.stringify(s.dialogs)}`);
        t = await native.tree();
        const box = node(t, 'dlg-delete')?.bounds;
        for (let i = 0; i < 6 && box; i++) {
          const id = (await native.keys('tab')).focused;
          const b = node(await native.tree(), id)?.bounds;
          if (!b || b.x < box.x - 1 || b.y < box.y - 1 || b.x + b.w > box.x + box.w + 1 || b.y + b.h > box.y + box.h + 1) { bad.push(`Tab salió del diálogo (${id})`); break; }
        }
        await native.keys('escape');
        s = await native.state();
        if (s.dialogs.length) bad.push(`Esc no cerró ${s.dialogs.join()}`);
        await native.keys('escape');
        return bad.slice(0, 8).join(' · ');
      });
      await check('C771 nativo: Álbumes a 720 y 980 px no corta la última tarjeta de la fila', async () => {
        const bad = [];
        const was = (await native.state()).window.bounds;
        await native.invoke('mv-albums');
        for (const w of [720, 980]) {
          await native.resize(w, 840);
          await sleep(300);
          const t = await native.tree();
          const list = node(t, 'lib-groups')?.bounds;
          const cards = t.nodes.filter((n) => /^group-\d+$/.test(n.id) && n.visible);
          if (!list || !cards.length) { bad.push(`${w}: sin tarjetas`); continue; }
          const cut = cards.filter((n) => n.bounds.x + n.bounds.w > list.x + list.w + 0.5);
          if (cut.length) bad.push(`${w}: ${cut.map((n) => n.id).join()} pasa el borde`);
        }
        await native.resize(Math.round(was.w), Math.round(was.h));
        await native.invoke('mv-songs');
        return bad.join(' · ');
      });
      await check('C921 nativo: los álbumes de la biblioteca de muestra son de su artista, no «Varios artistas»', async () => {
        await native.invoke('mv-albums');
        let m = null;
        for (let i = 0; i < 40 && !m; i++) { const x = (await native.state()).published?.music ?? {}; if (x.kind === 'Groups' && (x.group_list || []).length > 1) m = x; else await sleep(100); }
        await native.invoke('mv-songs');
        if (!m) return 'Álbumes no cargó';
        const named = m.group_list.filter((g) => g[0]);
        const various = named.filter((g) => g[2]);
        const noArtist = named.filter((g) => !g[1] && !g[2]);
        if (various.length) return `${various.length} de ${named.length} como «Varios artistas»: ${JSON.stringify(various.slice(0, 3))}`;
        if (named.length < 20) return `solo ${named.length} álbumes (uno por artista y disco)`;
        if (noArtist.length > named.length / 10) return `${noArtist.length} sin artista`;
        return '';
      });
      await check('C928 nativo: la página de un álbum y la de un artista abren con su tapa, su nombre y sus números', async () => {
        const bad = [];
        for (const [view, kind, cover] of [['albums', 'Álbum', /^(Sin )?[Pp]ortada/], ['artists', 'Artista', /foto del artista/i]]) {
          await native.invoke(`mv-${view}`);
          const g = await until(async () => { const x = await mus(); return x.kind === 'Groups' && x.group_list.length > 1 ? x : null; });
          if (!g) { bad.push(`${view}: sin tarjetas`); continue; }
          await native.invoke('group-0');
          const t = await until(async () => { const x = await native.tree(); return node(x, 'page-head') ? x : null; });
          if (!t) { bad.push(`${view}: la página no tiene cabecera`); continue; }
          if (node(t, 'page-head-kind')?.label !== kind) bad.push(`${view}: dice «${node(t, 'page-head-kind')?.label}»`);
          if (node(t, 'page-head-name')?.label !== (g.group_list[0][0] || node(t, 'page-head-name')?.label)) bad.push(`${view}: «${node(t, 'page-head-name')?.label}»`);
          if (!/\d+ temas?/.test(node(t, 'page-head-meta')?.label || '')) bad.push(`${view}: números «${node(t, 'page-head-meta')?.label}»`);
          if (!cover.test(node(t, 'page-head-cover')?.label || '')) bad.push(`${view}: tapa «${node(t, 'page-head-cover')?.label}»`);
          const head = node(t, 'page-head').bounds, list = node(t, 'lib-grid')?.bounds;
          if (!list || list.y < head.y + head.h - 1) bad.push(`${view}: la lista tapa la cabecera`);
          await native.invoke('lib-back');
        }
        await native.invoke('mv-songs');
        return bad.join(' · ');
      });
      await check('C781 nativo: las fotos de artista son redondas y las portadas de álbum cuadradas', async () => {
        const bad = [];
        for (const [view, want] of [['artists', /foto del artista/i], ['albums', /portada/i]]) {
          await native.invoke(`mv-${view}`);
          // the view and its cards arrive a frame or two apart: wait for the cards of this view
          const right = (a) => a && want.test(a.label || '') && !(view === 'albums' && /artista/i.test(a.label || ''));
          let art = null;
          for (let i = 0; i < 20; i++) {
            art = node(await native.tree(), 'group-0-art');
            if (right(art)) break;
            await sleep(150);
          }
          if (!art) { bad.push(`${view}: sin group-0-art`); continue; }
          if (!want.test(art.label || '') || (view === 'albums' && /artista/i.test(art.label || ''))) bad.push(`${view}: «${art.label}»`);
        }
        await native.invoke('mv-songs');
        return bad.join(' · ');
      });
      await check('nativo: scroll_frame_p95_ms (5214 temas, rueda)', async () => {
        await native.invoke('mv-songs');
        await call('GET', '/metrics?reset=1');
        for (let i = 0; i < 40; i++) await native.mouse('lib-grid', 'wheel', i < 20 ? -900 : 900);
        const m = await native.metrics();
        if (!(m.frame_ms?.n > 10)) return `solo ${m.frame_ms?.n} cuadros medidos`;
        console.log(`     (cuadro: p50 ${m.frame_ms.p50.toFixed(1)} ms, p95 ${m.frame_ms.p95.toFixed(1)} ms, máx ${m.frame_ms.max.toFixed(1)} ms, ${m.frame_ms.n} cuadros)`);
        return nativeBudget('scroll_frame_p95_ms', Math.round(m.frame_ms.p95 * 10) / 10, 'ms');
      });
      await check('C250/C251 nativo: «Eliminadas» de Música (restaurar, quitar de la lista) y ↻', async () => {
        const bad = [];
        await native.invoke('mv-songs');
        const before = (await mus()).rows;
        const rows = rowNodes(await native.tree());
        await native.invoke(`${rows[0].id}-tick`);
        await native.invoke(`${rows[1].id}-tick`);
        await native.keys('delete');
        await native.invoke('dlg-delete-ok');
        await native.invoke('mv-deleted');
        let m = await mus();
        if (m.trash.length !== 2) bad.push(`Eliminadas tiene ${m.trash.length}`);
        const t = await native.tree();
        for (const id of ['trash-hint', 'trash-0-restore', 'trash-0-forget']) if (!node(t, id)) bad.push(`falta ${id}`);
        const yt = m.trash.findIndex((d) => d.yt);
        if (yt >= 0 && node(t, `trash-${yt}-redownload`)?.enabled !== false) bad.push('«Volver a bajar» sin cola habilitado');
        await native.invoke('trash-0-restore');
        await native.invoke('trash-0-forget');
        m = await mus();
        if (m.trash.length) bad.push(`quedaron ${m.trash.length}`);
        if (node(await native.tree(), 'lib-empty')?.label !== 'No hay nada eliminado') bad.push('sin el vacío de Eliminadas');
        await native.invoke('mv-songs');
        if ((await mus()).rows !== before - 1) bad.push(`Todo tiene ${(await mus()).rows} (esperaba ${before - 1})`);
        const reads = (await mus()).reads;
        await native.invoke('btn-lib-refresh');
        if ((await mus()).reads <= reads) bad.push('↻ no releyó');
        return bad.join(' · ');
      });
      await check('C252 nativo: carpeta espejo de una playlist («Espejo ✓», su menú, dejar de mantenerla)', async () => {
        const bad = [];
        await native.invoke('pl-pl-run');
        if (node(await native.tree(), 'pl-mirror')?.label !== 'Carpeta espejo…') bad.push('sin «Carpeta espejo…»');
        await native.invoke('pl-mirror');
        const toast = await until(async () => { const x = await mus(); return x.toasts.find((y) => /^Carpeta espejo lista/.test(y)); });
        if (!toast) bad.push(`sin «Carpeta espejo lista»: ${JSON.stringify((await mus()).toasts)}`);
        if (node(await native.tree(), 'pl-mirror')?.label !== 'Espejo ✓') bad.push('no pasó a «Espejo ✓»');
        await native.invoke('pl-mirror');
        const t = await native.tree();
        for (const id of ['mirror-sync', 'mirror-open', 'mirror-off']) if (!node(t, id)) bad.push(`falta ${id}`);
        await native.invoke('mirror-off');
        if (node(await native.tree(), 'pl-mirror')?.label !== 'Carpeta espejo…') bad.push('«Dejar de mantenerla» no la soltó');
        await native.invoke('mv-songs');
        return bad.join(' · ');
      });
      await check('C253 nativo: a 900 px o menos, la barra del reproductor en dos filas', async () => {
        const bad = [];
        if (!(await mus()).player?.id) await native.invoke(rowNodes(await native.tree())[0].id);
        for (const [w, two] of [[1280, false], [860, true]]) {
          await native.resize(w, 820);
          const t = await native.tree();
          const song = node(t, 'player-locate')?.bounds;
          const play = node(t, 'player-play')?.bounds;
          if (!song || !play) { bad.push(`${w}: sin barra`); continue; }
          if ((play.y > song.y + song.h) !== two) bad.push(`${w}: ${two ? 'una fila' : 'dos filas'}`);
          const out = t.nodes.filter((n) => n.visible && /^player-/.test(n.id) && n.bounds.x + n.bounds.w > t.window.viewport.w + 1).map((n) => n.id);
          if (out.length) bad.push(`${w}: se sale ${out.join(', ')}`);
        }
        await native.resize(1280, 840);
        return bad.join(' · ');
      });
      await check('C254 nativo: sonando, cerrar no termina Bakin (keep-alive)', async () => {
        const m = await mus();
        if (m.player.playing && !m.keep_alive) return 'sonando y sin keep-alive';
        if (!m.player.playing && m.keep_alive) return 'en pausa y con keep-alive';
        return '';
      });
      // ---- B3: the web smoke's Música checks with their numbers (QA C46, C65, C86–C88), natively
      await check('C87 nativo: «Más escuchadas» dice cuántas veces sonó cada tema (columna «Escuchado»)', async () => {
        const bad = [];
        await native.invoke('mv-top');
        const t = await until(async () => { const x = await native.tree(); return node(x, 'list-head-format') && (await mus()).title?.startsWith('Más escuchadas') ? x : null; }, 4000);
        if (!t) return `sin la lista: «${(await mus()).title}»`;
        if (!((await mus()).rows > 0)) bad.push('la muestra no tiene temas escuchados');
        const head = node(t, 'list-head-format');
        const said = (n) => `${n?.text ?? ''} ${n?.label ?? ''}`;
        if (!/escuchado/i.test(said(head))) bad.push(`la columna dice «${said(head).trim()}»`);
        await native.invoke('mv-songs');
        const h2 = node(await native.tree(), 'list-head-format');
        if (/escuchado/i.test(said(h2))) bad.push('«Escuchado» quedó en «Todo»');
        return bad.join(' · ');
      });
      await check('C88 nativo: clic derecho en un tema › «Radio desde este tema»; ⤨ «Por artista»', async () => {
        const bad = [];
        await native.invoke('mv-songs');
        await until(async () => rowNodes(await native.tree()).length, 4000);
        const r = rowNodes(await native.tree())[1];
        await native.mouse(r.id, 'right');
        if (!(await until(async () => node(await native.tree(), 'row-radio')))) { await native.keys('escape'); return 'el menú del tema no tiene «Radio desde este tema»'; }
        await native.invoke('row-radio');
        const m = await until(async () => { const x = await mus(); return /^Radio de «/.test(x.title ?? '') ? x : null; }, 4000);
        if (!m) bad.push(`no abrió la radio: «${(await mus()).title}»`);
        else if (!(m.rows > 0)) bad.push('la radio está vacía');
        await native.invoke('mv-songs');
        // the player bar shows while something plays
        if (!node(await native.tree(), 'player-shuffle')) { await native.invoke(rowNodes(await native.tree())[2].id); await until(async () => node(await native.tree(), 'player-shuffle'), 3000); }
        await native.mouse('player-shuffle', 'right');
        if (!(await until(async () => node(await native.tree(), 'shuffle-artist'), 1500))) {
          // a menu left open takes the first right click
          await native.keys('escape');
          await native.mouse('player-shuffle', 'right');
        }
        if (!(await until(async () => node(await native.tree(), 'shuffle-artist'), 2000))) bad.push(`⤨ sin «Por artista»: ${(await native.tree()).nodes.filter((n) => /^shuffle-|menu/.test(n.id)).map((n) => n.id)}`);
        else {
          await native.invoke('shuffle-artist');
          const p = (await mus()).player;
          if (!p.shuffle || p.kind !== 'artist') bad.push(`⤨ por artista: ${JSON.stringify(p)}`);
          await native.invoke('player-shuffle');
        }
        return bad.join(' · ');
      });
      await check('C86 nativo: Estadísticas por semana, mes, año y todo (reproducciones, minutos, temas, por hora)', async () => {
        const bad = [];
        await native.invoke('mv-stats');
        for (const span of ['week', 'month', 'year', 'all']) {
          await native.invoke(`st-span-${span}`);
          const t = await until(async () => { const x = await native.tree(); return node(x, 'st-plays') || node(x, 'st-none') ? x : null; }, 4000);
          if (!t) { bad.push(`${span}: sin cifras ni «nada todavía»`); continue; }
          if (span === 'all') {
            for (const id of ['st-plays', 'st-minutes', 'st-songs']) if (!node(t, id)) bad.push(`todo: falta ${id}`);
            const hours = t.nodes.filter((n) => /^st-hour-\d+$/.test(n.id)).length;
            if (hours !== 24) bad.push(`todo: ${hours} barras por hora (24)`);
            if (!t.nodes.some((n) => /^st-song-\d+$/.test(n.id))) bad.push('todo: sin los temas más escuchados');
            if (!t.nodes.some((n) => /^st-artist-\d+$/.test(n.id))) bad.push('todo: sin los artistas');
          }
        }
        await native.invoke('mv-songs');
        return bad.join(' · ');
      });
      await check('C46 nativo: los filtros de fondos (forma, resolución, color) no están en Música', async () => {
        await native.invoke('mv-songs');
        const t = await native.tree();
        const found = ['lib-orient', 'lib-minpx', 'lib-color-chip'].filter((id) => node(t, id));
        return found.length ? `en Música: ${found.join(', ')}` : '';
      });
      // the 0.13 review: a fast flick went up and back down while the list drew itself; natively
      // each notch moves the list where it is, never back (25 quick notches each way)
      await check('C65 nativo: 25 vueltas rápidas de rueda nunca van para atrás (5214 temas)', async () => {
        await native.invoke('mv-songs');
        for (let i = 0; i < 60; i++) await native.mouse('lib-grid', 'wheel', 12000);  // the top
        const top = async () => {
          const t = await native.tree();
          const grid = node(t, 'lib-grid').bounds;
          return rowNodes(t).filter((n) => n.visible && n.bounds.y >= grid.y - 1).sort((a, b) => a.bounds.y - b.bounds.y)[0]?.id;
        };
        const out = {};
        for (const dir of [-1, 1]) {
          const seen = [await top()];
          for (let i = 0; i < 25; i++) { await native.mouse('lib-grid', 'wheel', 120 * dir); seen.push(await top()); }
          // a row that was at the top comes back only if the list went backwards
          let back = 0;
          for (let i = 1; i < seen.length; i++) if (seen[i] !== seen[i - 1] && seen.slice(0, i - 1).includes(seen[i])) back++;
          out[dir < 0 ? 'down' : 'up'] = { back, moved: new Set(seen).size - 1 };
        }
        if (out.down.back || out.up.back) return `la rueda fue para atrás: ${JSON.stringify(out)}`;
        if (out.down.moved < 10 || out.up.moved < 10) return `la rueda casi no movió la lista: ${JSON.stringify(out)}`;
        return '';
      });
      await check('nativo: sin pánicos ni errores (Música)', noProblems);
      await close();
    }

    // ---- Descargas, Convertir and the hub, native (PLAN-1.0 α6, QA C260–C265): this binary's own
    // queue (BAKIN_QUEUE=rust in the copy) and yt-dlp's stand-in (bakin-fake-ytdlp: Bakin's real
    // arguments in, yt-dlp's lines out, a generated WAV; never the network)
    const fakeYt = process.env.BAKIN_SMOKE_FAKE_YTDLP;
    const dlHome = path.join(work, 'home-dl');
    const dlRoot = path.join(work, 'descargas');
    fs.mkdirSync(dlHome, { recursive: true });
    fs.writeFileSync(path.join(dlHome, 'ui-settings.json'), JSON.stringify({ out_dir: dlRoot }));
    const SECRET = 'zzSMOKEcookieVALUEzz';
    // the rest of the hub (QA C4–C121 natively, C270–C275): the sidecar answers from saved pages
    // (BAKIN_FAKE_YTMUSIC / _SPOTIFY / _WALLHAVEN, only with BAKIN_HOME), and «GitHub» and the
    // thumbnails' CDN are a folder of generated files (BAKIN_NET_FIXTURES): never the network
    const fx = path.join(work, 'net-fixtures');
    fs.mkdirSync(fx, { recursive: true });
    const { createHash } = await import('node:crypto');
    const sha256 = (b) => createHash('sha256').update(b).digest('hex');
    const ytdlpFixture = fakeYt && fs.existsSync(fakeYt) ? fs.readFileSync(fakeYt) : Buffer.from('MZ');
    fs.writeFileSync(path.join(fx, 'yt-dlp.exe'), ytdlpFixture);
    fs.writeFileSync(path.join(fx, 'SHA2-256SUMS'), `${'0'.repeat(64)}  yt-dlp_linux\n${sha256(ytdlpFixture)}  yt-dlp.exe\n`);
    // two thumbnails: a 1×1 PNG and something that isn't a picture
    fs.writeFileSync(path.join(fx, 'cover1.png'), Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==', 'base64'));
    fs.writeFileSync(path.join(fx, 'page.jpg'), '<html>no</html>');
    const fakeCat = path.join(work, 'fake-ytmusic.json');
    fs.writeFileSync(fakeCat, JSON.stringify({ search: { songs: [
      { resultType: 'song', videoId: 'aaaaaaaaaaa', title: 'Tema de prueba', artists: [{ name: 'Artista de prueba' }], album: { name: 'Disco de prueba' }, duration_seconds: 180, isAvailable: true },
      { resultType: 'song', videoId: 'bbbbbbbbbbb', title: 'Otro tema', artists: [{ name: 'Artista de prueba' }], duration_seconds: 200 }], albums: [{ resultType: 'album', browseId: 'MPREb_prueba', title: 'Disco de prueba', type: 'Album', year: '2026', artists: [{ name: 'Artista de prueba' }], playlistId: 'OLAK5uy_prueba' }] },
      album: { title: 'Disco de prueba', type: 'Album', year: '2026', artists: [{ name: 'Artista de prueba' }], audioPlaylistId: 'OLAK5uy_prueba', tracks: [{ videoId: 'ccccccccccc', title: 'Pista uno', artists: [{ name: 'Artista de prueba' }] }, { videoId: 'ddddddddddd', title: 'Pista dos', artists: [{ name: 'Artista de prueba' }] }] },
      // bakin-catalog's specifics (C511–C513): nothing found, the same song twice, YouTube's 429
      queries: { 'zzqx nada': {}, marea: { songs: [{ resultType: 'song', videoId: 'eeeeeeeeeee', title: 'Marea', artists: [{ name: 'Luna' }], duration_seconds: 200, videoType: 'MUSIC_VIDEO_TYPE_ATV' }, { resultType: 'song', videoId: 'fffffffffff', title: 'Marea (Video Oficial)', artists: [{ name: 'Luna' }], duration_seconds: 201, videoType: 'MUSIC_VIDEO_TYPE_OMV' }] } },
      errors: { bloqueo: 'Server returned HTTP 429: Too Many Requests.' } }));
    const fakeSp = path.join(work, 'fake-spotify.html');
    fs.writeFileSync(fakeSp, '<script id="__NEXT_DATA__" type="application/json">{"props": {"pageProps": {"state": {"data": {"entity": {"type": "album", "name": "Lista de prueba", "trackList": [{"title": "Tema de prueba", "subtitle": "Artista de prueba", "duration": 180000}, {"title": "Algo que no existe", "subtitle": "Nadie", "duration": 90000}]}}}}}}</script>');
    const fakeWh = path.join(work, 'fake-wallhaven.json');
    // the large thumbnail and the small one, like Wallhaven's API (C49: the grid loads the small one)
    fs.writeFileSync(fakeWh, JSON.stringify({ items: Array.from({ length: 12 }, (_, i) => ({ id: `fake${i}`, url: '', path: `https://w.wallhaven.cc/full/fa/wallhaven-fake${i}.png`, thumb: `https://th.wallhaven.cc/lg/fa/fake${i}.jpg`, small: `https://th.wallhaven.cc/small/fa/fake${i}.jpg`, width: 1920, height: i % 3 ? 1080 : 1200, resolution: i % 3 ? '1920x1080' : '1920x1200', ratio: '1.78', file_size: 1000, file_type: 'image/png', purity: 'sfw', category: 'general', colors: [], have: i === 3 })), page: 1, last_page: 1, total: 12, seed: null }));
    // a followed list whose last check brought 2, had 1 and failed 1 (C97), checked just now
    const now = Date.now() / 1000;
    fs.writeFileSync(path.join(dlHome, 'follows.json'), JSON.stringify({ _v: 1, follows: [{ id: 'smoke1', kind: 'media', url: 'https://www.youtube.com/playlist?list=PLsmoke', title: 'Lista seguida de prueba', preset: 'bimusic', every_hours: 168, last_check: now, enabled: true, history: [{ at: now - 60, outcome: 'ok', new: 2, skipped: 1, failed: ['El video es privado.'] }] }] }));
    // Wallhaven's API and files (generated PNGs: 2400×1350, fake3 1600×900); never the network
    const { deflateSync } = await import('node:zlib');
    const crcTable = Array.from({ length: 256 }, (_, n) => { let c = n; for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1; return c >>> 0; });
    const crc32 = (b) => { let c = 0xffffffff; for (const x of b) c = crcTable[(c ^ x) & 0xff] ^ (c >>> 8); return (c ^ 0xffffffff) >>> 0; };
    const chunk = (type, data) => { const t = Buffer.from(type); const len = Buffer.alloc(4); len.writeUInt32BE(data.length); const crc = Buffer.alloc(4); crc.writeUInt32BE(crc32(Buffer.concat([t, data]))); return Buffer.concat([len, t, data, crc]); };
    const png = (w, h, rgb) => {
      const row = Buffer.alloc(1 + w * 3); for (let x = 0; x < w; x++) { row[1 + 3 * x] = rgb[0]; row[2 + 3 * x] = rgb[1]; row[3 + 3 * x] = (rgb[2] + (x >> 6)) & 255; }
      const ihdr = Buffer.alloc(13); ihdr.writeUInt32BE(w, 0); ihdr.writeUInt32BE(h, 4); ihdr[8] = 8; ihdr[9] = 2;
      return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk('IHDR', ihdr), chunk('IDAT', deflateSync(Buffer.concat(Array(h).fill(row)))), chunk('IEND', Buffer.alloc(0))]);
    };
    for (let i = 0; i < 7; i++) {
      const [w, h] = i === 3 ? [1600, 900] : [2400, 1350];
      fs.writeFileSync(path.join(fx, `wallhaven-fake${i}.png`), png(w, h, [40 * i, 90, 160]));
      fs.writeFileSync(path.join(fx, `fake${i}`), JSON.stringify({ data: { id: `fake${i}`, path: `https://w.wallhaven.cc/full/fa/wallhaven-fake${i}.png`, resolution: `${w}x${h}`, dimension_x: w, dimension_y: h, tags: [{ name: 'prueba' }, { name: 'Azul' }] } }));
    }
    const binDir = path.join(work, 'papelera');
    // C734: «Agregar archivos…» in Convertir answers these two (written by the check itself)
    const cvPick = ['uno.bmp', 'dos.bmp'].map((n) => path.join(work, 'convertir2', n));
    const hubEnv = { BAKIN_FAKE_YTMUSIC: fakeCat, BAKIN_FAKE_SPOTIFY: fakeSp, BAKIN_FAKE_WALLHAVEN: fakeWh, BAKIN_NET_FIXTURES: fx, BAKIN_FAKE_BIN: binDir, BAKIN_FAKE_PICK: path.join(work, 'datos-nuevos'), BAKIN_FAKE_PICK_FILES: cvPick.join(';') };
    if (fakeYt && fs.existsSync(fakeYt)) {
      Object.assign(process.env, { BAKIN_QUEUE: 'rust', BAKIN_FAKE_YTDLP: fakeYt, ...hubEnv });
      await open('dl', []);
      delete process.env.BAKIN_QUEUE; delete process.env.BAKIN_FAKE_YTDLP;
      for (const k of Object.keys(hubEnv)) delete process.env[k];
    } else {
      failures.push('nativo: falta bakin-fake-ytdlp (BAKIN_SMOKE_FAKE_YTDLP)');
    }
    if (probe && fakeYt) {
      const queue = async () => (await native.engine('get_state')).queue;
      const idle = async (ms = 20000) => { for (let t = 0; t < ms; t += 250) { const q = await queue(); if (!q.total) return q; await sleep(250); } return queue(); };
      const alive = (pid) => { try { process.kill(pid, 0); return true; } catch { return false; } };
      const typed = (s) => s.split('').map((ch) => (ch === ' ' ? 'space' : ch)).join(' ');
      const showTab = async (id) => {
        if (!node(await native.tree(), `view-${id}`)) {
          if (!node(await native.tree(), `view-menu-${id}`)) await native.invoke('view-more');
          await native.invoke(`view-menu-${id}`);
          await native.keys('escape');
        }
        await native.invoke(`view-${id}`);
      };
      await check('C12 nativo: un enlace baja con la cola de este binario (yt-dlp falso)', async () => {
        const r = await native.engine('start', { mode: 'download', url: 'https://www.youtube.com/watch?v=abcdefghijk', options: { preset: 'bimusic' } });
        if (!r?.ok) return `start: ${JSON.stringify(r)}`;
        await idle();
        const dir = path.join(dlRoot, 'Música');
        if (!fs.existsSync(dir) || !fs.readdirSync(dir).some((n) => n.endsWith('.wav'))) return 'no quedó el tema en descargas/Música';
        if (!fs.readFileSync(path.join(dir, 'archive.txt'), 'utf8').includes('abcdefghijk')) return 'archive.txt sin el id';
        return '';
      });
      await check('C950 nativo: un tema con la radio automática de YouTube (list=RD…) baja solo ese tema', async () => {
        const bad = [];
        const url = 'https://www.youtube.com/watch?v=radioradio1&list=RDradioradio1&start_radio=1';
        const r = await native.engine('start', { mode: 'download', url, options: { preset: 'bimusic' } });
        if (!r?.ok) return `start: ${JSON.stringify(r)}`;
        const q = await queue();
        if (q.total > 1) bad.push(`la cola tiene ${q.total}`);
        const queued = JSON.stringify(q);
        if (/list=RD|start_radio/.test(queued)) bad.push(`en la cola sigue la lista: ${queued.slice(0, 200)}`);
        await idle();
        const args = fs.readFileSync(path.join(dlRoot, 'Música', 'fake-args.txt'), 'utf8');
        if (!args.includes('--no-playlist')) bad.push('yt-dlp sin --no-playlist');
        if (/list=RD|start_radio/.test(args)) bad.push('yt-dlp recibió la lista');
        if (!args.includes('watch?v=radioradio1')) bad.push('yt-dlp sin el tema');
        if (!/--playlist-end\s+500/.test(args)) bad.push('sin el tope de 500 (C952)');
        return bad.join(' · ');
      });
      await check('C260 nativo: Descargas muestra lo terminado y el anillo se va', async () => {
        await showTab('downloads');
        const t = await native.tree();
        const bad = [];
        if (!t.nodes.some((n) => /^dl-d-/.test(n.id))) bad.push('sin «Listas · hoy»');
        if (node(t, 'tb-progress')) bad.push('el anillo sigue con nada en la cola');
        return bad.join(' · ');
      });
      await check('C261 nativo: ✕ corta la descarga y mata a yt-dlp y lo que abrió (Job object)', async () => {
        await native.engine('start', { mode: 'download', url: 'https://www.youtube.com/watch?v=slowslowslo', options: { preset: 'bimusic' } });
        const pidFile = path.join(dlRoot, 'Música', 'fake-child.pid');
        for (let i = 0; i < 80 && !fs.existsSync(pidFile); i++) await sleep(250);
        if (!fs.existsSync(pidFile)) return 'el yt-dlp falso no arrancó';
        await sleep(800);
        const t = await native.tree();
        const bad = [];
        if (!node(t, 'dl-now')) bad.push('sin «Bajando ahora»');
        if (!node(t, 'tb-progress')) bad.push('sin anillo');
        const pid = Number(fs.readFileSync(pidFile, 'utf8'));
        await native.invoke('dl-now-x');
        await idle(10000);
        for (let i = 0; i < 40 && alive(pid); i++) await sleep(250);
        if (alive(pid)) bad.push(`el hijo de yt-dlp (${pid}) sigue vivo`);
        return bad.join(' · ');
      });
      await check('C262 nativo: «YouTube frenó» pausa la música 6 h, el enlace primero', async () => {
        await native.engine('start', { mode: 'download', url: 'https://www.youtube.com/watch?v=botbotbotbo', options: { preset: 'bimusic' } });
        let q;
        for (let i = 0; i < 80; i++) { q = await queue(); if (q.paused) break; await sleep(250); }
        const media = q.lanes.find((l) => l.id === 'media');
        const bad = [];
        if (!media?.held?.until) bad.push(`sin freno: ${JSON.stringify(media)}`);
        else if (Math.abs(media.held.until - (Date.now() / 1000 + 6 * 3600)) > 120) bad.push(`freno hasta ${media.held.until}`);
        if (!q.items.some((i) => /botbotbotbo/.test(i.title))) bad.push('el enlace no quedó en la cola');
        await sleep(300);
        if (!node(await native.tree(), 'dl-banner')) bad.push('sin el aviso de pausa');
        await native.engine('cancel');
        await idle(5000);
        return bad.join(' · ');
      });
      await check('C263 nativo: Ctrl D abre el hub en «Un enlace»; analizar y «Descargar» encola', async () => {
        await native.keys('ctrl-d');
        let s = await native.state();
        if (!s.dialogs.includes('hub')) return `Ctrl D: ${JSON.stringify(s.dialogs)}`;
        await native.invoke('hub-link');
        await native.keys(typed('https://music.youtube.com/watch?v=linklinklin'));
        // the box's first choice (Enter's) is «Elegir formato y preset…», like the web's media mode
        for (let i = 0; i < 12 && !node(await native.tree(), 'hub-link-result-0'); i++) await sleep(250);
        if (!node(await native.tree(), 'hub-link-result-0')) return 'el enlace no ofrece qué hacer';
        await native.invoke('hub-link-result-0');
        // B13 (QA C731): the hub gives way to the web's «Descargar música o video» (`#media-dialog`)
        for (let i = 0; i < 40 && !node(await native.tree(), 'md-detected-kind'); i++) await sleep(250);
        const kind = node(await native.tree(), 'md-detected-kind')?.label ?? '';
        if (kind !== 'Música') return `análisis: «${kind}» (${await text('md-detected-why')})`;
        s = await native.state();
        if (!s.dialogs.includes('media-dialog') || s.dialogs.includes('hub')) return `diálogos: ${JSON.stringify(s.dialogs)}`;
        // a user can reach «Descargar»: the panel never grows past the window (its body scrolls),
        // so the probe's click wheels it into view first, as the user would
        const mt = await native.tree();
        const panel = node(mt, 'media-dialog')?.bounds;
        if (panel && panel.y + panel.h > mt.window.viewport.h + 1) return `el diálogo pasa el borde de la ventana (${panel.y + panel.h} > ${mt.window.viewport.h})`;
        await native.invoke('md-go');
        await sleep(500);
        s = await native.state();
        if (s.dialogs.length) return `quedó abierto al encolar: ${JSON.stringify(s.dialogs)}`;
        await idle();
        return fs.readdirSync(path.join(dlRoot, 'Música')).some((n) => n.includes('linklinklin')) ? '' : 'no bajó el enlace del hub';
      });
      await check('C264 nativo: Convertir con archivos generados (BMP → JPG)', async () => {
        const src = path.join(work, 'convertir');
        fs.mkdirSync(src, { recursive: true });
        // a 2×2 24-bit BMP (no checksums to get wrong)
        const bmp = Buffer.alloc(70); bmp.write('BM', 0); bmp.writeUInt32LE(70, 2); bmp.writeUInt32LE(54, 10); bmp.writeUInt32LE(40, 14);
        bmp.writeInt32LE(2, 18); bmp.writeInt32LE(2, 22); bmp.writeUInt16LE(1, 26); bmp.writeUInt16LE(24, 28); bmp.writeUInt32LE(16, 34); bmp.fill(0x80, 54);
        fs.writeFileSync(path.join(src, 'muestra.bmp'), bmp);
        await showTab('convert');
        if (!node(await native.tree(), 'cv-drop')) return 'Convertir sin su zona para soltar';
        const r = await native.engine('convert_start', { paths: [path.join(src, 'muestra.bmp')], options: { target: 'jpg' } });
        if (!r?.ok) return `convert_start: ${JSON.stringify(r)}`;
        await idle();
        return fs.existsSync(path.join(src, 'muestra.jpg')) ? '' : 'no quedó muestra.jpg';
      });
      await check('C657 nativo: Convertir tiene su lateral (Convertir a, Imagen, Dónde guardar) y su tarjeta vacía (B13)', async () => {
        await showTab('convert');
        await sleep(300);
        const t = await native.tree();
        const bad = ['side-convert', 'cv-kind', 'cv-format', 'cv-quality', 'cv-size', 'cv-where', 'cv-meta', 'cv-drop-add', 'cv-go'].filter((id) => !node(t, id)).map((id) => `falta ${id}`);
        // the list is empty here (C264 queued its file through the engine): the empty state and «Convertir» off
        if (!node(t, 'cv-f-0') && !node(t, 'cv-drop-empty')) bad.push('sin «Arrastra archivos aquí»');
        await native.invoke('cv-kind-audio');
        await sleep(200);
        if (!node(await native.tree(), 'cv-aq-hint')) bad.push('Audio sin su línea de kbps');
        await native.invoke('cv-kind-image');
        return bad.join(' · ');
      });
      await check('C265 nativo: las cookies nunca en /state, el árbol ni lo que escribe la copia', async () => {
        const c = path.join(work, 'cookies.txt');
        fs.writeFileSync(c, `# Netscape HTTP Cookie File\n.youtube.com\tTRUE\t/\tTRUE\t${Math.floor(Date.now() / 1000) + 86400}\tSID\t${SECRET}\n`);
        const r = await native.engine('cookies_import', { path: c });
        if (!r?.ok) return `cookies_import: ${JSON.stringify(r)}`;
        await native.engine('start', { mode: 'download', url: 'https://music.youtube.com/watch?v=ageageageag', options: { preset: 'biliked' } });
        await idle();
        const bad = [];
        const st = JSON.stringify(await native.state()) + JSON.stringify(await native.tree()) + JSON.stringify(await native.engine('get_state')) + JSON.stringify(await native.engine('cookies_status'));
        if (st.includes(SECRET)) bad.push('en la sonda');
        const walk = (d) => fs.readdirSync(d, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? walk(path.join(d, e.name)) : [path.join(d, e.name)]));
        for (const f of [...walk(dlHome), ...walk(dlRoot), path.join(work, 'dl-out.txt')]) {
          if (/\.(bin|wav)$/.test(f) || !fs.existsSync(f)) continue;  // the vault's blobs are encrypted
          if (fs.readFileSync(f).includes(SECRET)) bad.push(path.relative(work, f));
        }
        if (fs.readdirSync(path.join(dlHome, 'vault')).some((n) => n.startsWith('run-'))) bad.push('quedó la copia en claro');
        return bad.join(' · ');
      });
      // ---- the rest of Descargas and the hub natively (QA C4–C121 with their numbers; C270–C275)
      const say = async (id) => { const n = node(await native.tree(), id); return n ? (n.text ?? n.label ?? '') : null; };
      const waitFor = async (id, ms = 20000) => { for (let t = 0; t < ms; t += 250) { if (node(await native.tree(), id)) return true; await sleep(250); } return false; };
      const hubOn = async (section) => {
        // «Descargar» (the button: Ctrl D needs the focus in the window's body), then the section
        if (!(await native.state()).dialogs.includes('hub')) { await native.invoke('btn-download'); await waitFor('hub-nav', 5000); }
        // only when it's another section (the one already chosen isn't a control to press)
        const marker = { link: 'hub-link', catalog: 'cat-search', spotify: 'sp-resolve', wallhaven: 'wh-go' }[section];
        if (!node(await native.tree(), marker)) await native.invoke(`hub-nav-${section}`);
        await sleep(200);
        if (process.env.SMOKE_DEBUG) { const t = await native.tree(); console.log('DEBUG hubOn', section, JSON.stringify((await native.state()).dialogs), t.nodes.filter((n) => /^(hub|ps-|pe-|cat-|wh-)/.test(n.id)).map((n) => n.id).slice(0, 30).join(',')); }
      };
      const HUB_DIALOGS = ['hub', 'media-dialog', 'follow-dialog', 'preset-dialog'];
      const hubClose = async () => { for (let i = 0; i < 3 && (await native.state()).dialogs.some((d) => HUB_DIALOGS.includes(d)); i++) { await native.keys('escape'); await sleep(200); } };
      const allClose = async () => { for (let i = 0; i < 4 && (await native.state()).dialogs.length; i++) { await native.keys('escape'); await sleep(200); } };
      await native.engine('resume_queue');
      await check('C4 nativo: un enlace de YouTube ofrece «Elegir formato y preset…», «Descargar …» y «Seguir…»', async () => {
        await hubOn('link');
        await native.invoke('hub-link');
        await native.keys(typed('https://www.youtube.com/watch?v=choicechoic'));
        await waitFor('hub-link-result-2', 3000);
        const t = await native.tree();
        const miss = ['hub-nav', 'hub-link', 'hub-lead', 'hub-hint', 'hub-liked-go', 'hub-link-result-0', 'hub-link-result-1', 'hub-link-result-2'].filter((id) => !node(t, id));
        const labels = [0, 1, 2].map((i) => node(t, `hub-link-result-${i}`)?.label ?? '');
        const bad = [];
        if (miss.length) bad.push(`faltan ${miss.join(', ')}`);
        if (labels[0] !== 'Elegir formato y preset…' || !/^Descargar youtube\.com\/watch/.test(labels[1]) || labels[2] !== 'Seguir…') bad.push(`opciones «${labels.join(' | ')}»`);
        // «Elegir formato y preset…»: the web's dialog, with the preset and «Descargar»
        await native.invoke('hub-link-result-0');
        if (!(await waitFor('md-go', 5000))) bad.push('sin «Descargar» después de elegir');
        if (!node(await native.tree(), 'md-preset')) bad.push('sin el preset');
        await hubClose();
        return bad.join(' · ');
      });
      await check('C42 nativo: analizar dice «Detectado: música» y elige el preset de música del sitio', async () => {
        const r = await native.engine('media_analyze', { url: 'https://music.youtube.com/watch?v=detectdetec' });
        if (r?.detected?.kind !== 'audio') return `detectado: ${JSON.stringify(r?.detected)}`;
        const ms = await native.engine('media_settings');
        const p = (ms.presets || []).find((x) => x.id === r.suggested?.preset);
        return p?.mode === 'audio' ? '' : `preset sugerido: ${JSON.stringify(r.suggested)}`;
      });
      await check('C64 nativo: «Descargar» tiene sus cuatro entradas, sin botones abajo (como la web)', async () => {
        await native.invoke('btn-download');
        await sleep(300);
        const t = await native.tree();
        const miss = ['hub-nav-catalog', 'hub-nav-spotify', 'hub-nav-wallhaven', 'hub-nav-link'].filter((id) => !node(t, id));
        const extra = ['hub-presets', 'btn-tools', 'hub-close'].filter((id) => node(t, id));
        await hubClose();
        return [miss.length ? `faltan ${miss.join(', ')}` : '', extra.length ? `sobran ${extra.join(', ')}` : ''].filter(Boolean).join(' · ');
      });
      await check('C271 nativo: un preset nuevo desde «Presets»', async () => {
        await hubClose();
        await native.invoke('btn-settings');
        await waitFor('set-nav-downloads', 5000);
        await native.invoke('set-nav-downloads');
        await waitFor('btn-presets', 5000);
        await native.invoke('btn-presets');
        if (!(await waitFor('ps-new', 5000))) { await allClose(); return 'sin el editor de presets'; }
        const bad = [];
        // Presets opens over Configuración, as the web (QA C738)
        if (!(await native.state()).dialogs.includes('settings')) bad.push(`Configuración se cerró: ${JSON.stringify((await native.state()).dialogs)}`);
        await native.invoke('ps-new');
        for (let i = 0; i < 20 && !/^Preset nuevo/.test(await text('ps-name')); i++) await sleep(250);
        await native.invoke('ps-name');
        await native.keys('ctrl-a ' + typed('Preset de prueba'));
        await native.invoke('ps-save');
        await sleep(600);
        const ms = await native.engine('media_settings');
        const p = (ms.presets || []).find((x) => x.name === 'Preset de prueba');
        await hubClose();
        if (!(await native.state()).dialogs.includes('settings')) bad.push('cerrar Presets cerró Configuración');
        await allClose();
        for (const x of (ms.presets || []).filter((x) => /^(Preset de prueba|Preset nuevo)/.test(x.name))) await native.engine('media_delete_preset', { preset_id: x.id });
        if (!p) bad.push(`no quedó el preset (${(ms.presets || []).map((x) => x.name).join(', ')})`);
        return bad.join(' · ');
      });
      await check('C111 nativo: el hub abre con su borde de arriba a la misma altura y el mismo ancho en cada sección', async () => {
        await hubOn('link');
        const a = node(await native.tree(), 'hub')?.bounds;
        await native.invoke('hub-nav-wallhaven');
        await sleep(200);
        const b = node(await native.tree(), 'hub')?.bounds;
        await hubClose();
        if (!a || !b) return 'sin el hub';
        // like the web's #download-hub (72rem): one width for every section, the nav at its left
        if (a.w !== b.w) return `cambió de ancho (${a.w} → ${b.w})`;
        return Math.abs(a.y - b.y) <= 1 ? '' : `arriba en ${a.y} y luego en ${b.y}`;
      });
      await check('C90 nativo: «Buscar música» busca en el catálogo (guardado) y tilda para bajar', async () => {
        await hubOn('catalog');
        await native.invoke('hub-query');
        await native.keys(typed('tema'));
        await native.invoke('cat-search');
        if (!(await waitFor('cat-0'))) { const n = await say('hub-note'); await hubClose(); return `sin resultados (${n})`; }
        await native.invoke('cat-0-check');
        const label = await say('cat-download');
        await hubClose();
        return /1/.test(label ?? '') ? '' : `«${label}»`;
      });
      await check('C656 nativo: «Buscar música» abre con el foco en su cuadro y Enter busca (B13)', async () => {
        await hubClose();
        await native.invoke('btn-download');
        await waitFor('hub-nav', 5000);
        await native.invoke('hub-nav-catalog');
        await sleep(300);
        const bad = [];
        if (!node(await native.tree(), 'hub-query')?.focused) bad.push('el cuadro no tiene el foco');
        await native.invoke('hub-query');
        await native.keys(typed('tema') + ' enter');
        if (!(await waitFor('cat-0'))) bad.push(`Enter no buscó (${await say('hub-note')})`);
        await hubClose();
        return bad.join(' · ');
      });
      // ---- B13 area b, second pass (QA C731–C738): the web's dialogs and the smaller pieces
      await check('C731 nativo: «Elegir formato y preset…»: video a 720p encola con esa elección y «Bajando… [Ver]»', async () => {
        await hubOn('link');
        await native.invoke('hub-link');
        await native.keys(typed('https://www.youtube.com/watch?v=formatoform'));
        if (!(await waitFor('hub-link-result-0', 3000))) { await hubClose(); return 'sin opciones'; }
        await native.invoke('hub-link-result-0');
        if (!(await waitFor('md-go', 5000))) { await hubClose(); return 'sin el diálogo'; }
        const bad = [];
        for (const id of ['md-urls', 'md-preset', 'md-mode-audio', 'md-mode-video', 'md-format-mp3', 'md-summary', 'md-cancel']) if (!node(await native.tree(), id)) bad.push(`falta ${id}`);
        await native.invoke('md-mode-video');
        if (!(await waitFor('md-height-720', 2000))) bad.push('Video sin «Resolución máxima»');
        await native.invoke('md-height-720');
        await native.invoke('md-go');
        let toast = '';
        for (let i = 0; i < 20 && !toast; i++) { toast = (await native.tree()).nodes.find((n) => /^(Bajando…|En cola)/.test(n.label ?? n.text ?? ''))?.label ?? ''; if (!toast) await sleep(150); }
        if (!toast) bad.push('sin «Bajando…»');
        const act = (await native.tree()).nodes.find((n) => /^music-toast-\d+-action$/.test(n.id));
        if (act?.label !== 'Ver') bad.push(`la acción del aviso: ${act?.label}`);
        const q = await queue();
        const item = (q.items || []).find((i) => /formatoform/.test(i.title)) ?? null;
        await idle();
        if (act) { await native.invoke(act.id); await sleep(300); if (!node(await native.tree(), 'dl-card')) bad.push('«Ver» no llevó a Descargas'); }
        // the queue says what was chosen in its title: «… (Video)»
        if (item && !/Video/.test(item.title)) bad.push(`en cola como «${item.title}»`);
        return bad.join(' · ');
      });
      await check('C732 nativo: «Seguir…» abre «Seguir» (preset, cada cuánto, solo lo nuevo) y lo sigue', async () => {
        await hubOn('link');
        await native.invoke('hub-link');
        await native.keys(typed('https://www.youtube.com/playlist?list=PLseguirdlg'));
        if (!(await waitFor('hub-link-result-2', 3000))) { await hubClose(); return 'sin «Seguir…»'; }
        await native.invoke('hub-link-result-2');
        if (!(await waitFor('fw-go', 5000))) { await hubClose(); return 'sin el diálogo «Seguir»'; }
        const bad = [];
        for (const id of ['fw-lead', 'fw-preset', 'fw-every-24', 'fw-new']) if (!node(await native.tree(), id)) bad.push(`falta ${id}`);
        await native.invoke('fw-every-168');
        await native.invoke('fw-new');  // off: nothing to read first
        await native.invoke('fw-go');
        let f;
        for (let i = 0; i < 40 && !f; i++) { f = ((await native.engine('follows_list')).follows || []).find((x) => /PLseguirdlg/.test(x.url)); if (!f) await sleep(250); }
        if (!f) bad.push('no quedó seguido');
        else {
          if (f.every_hours !== 168) bad.push(`cada ${f.every_hours} h`);
          await native.engine('follow_remove', { follow_id: f.id });
        }
        if ((await native.state()).dialogs.length) bad.push('quedó abierto');
        await allClose();
        return bad.join(' · ');
      });
      await check('C736 nativo: el cuadro de enlaces vacío ofrece los recientes (Enter baja)', async () => {
        await hubOn('link');
        await native.invoke('hub-link');
        await sleep(300);
        const first = node(await native.tree(), 'hub-link-result-0');
        await hubClose();
        // C731 used «formatoform» last
        return /formatoform/.test(first?.label ?? '') ? '' : `primero: «${first?.label}»`;
      });
      // ---- B13 area b, final pass (QA C790–C804)
      await check('C797/C804 nativo: «Elegir formato…», «Seguir» y Presets abren con el foco en el preset; la línea de «Seguir» no se corta', async () => {
        const bad = [];
        await hubOn('link');
        await native.invoke('hub-link');
        await native.keys(typed('https://www.youtube.com/playlist?list=PLfocofinal'));
        if (!(await waitFor('hub-link-result-2', 3000))) { await hubClose(); return 'sin opciones'; }
        await native.invoke('hub-link-result-0');
        if (!(await waitFor('md-preset', 5000))) bad.push('sin el diálogo de formato');
        else { await sleep(300); if (!node(await native.tree(), 'md-preset')?.focused) bad.push('formato: el preset sin foco'); }
        await allClose();
        await hubOn('link');
        await native.invoke('hub-link');
        await native.keys(typed('https://www.youtube.com/playlist?list=PLfocofinal'));
        if (await waitFor('hub-link-result-2', 3000)) {
          await native.invoke('hub-link-result-2');
          if (!(await waitFor('fw-preset', 5000))) bad.push('sin «Seguir»');
          else {
            await sleep(300);
            const t = await native.tree();
            if (!node(t, 'fw-preset')?.focused) bad.push('Seguir: el preset sin foco');
            if (node(t, 'fw-lead')?.clipped) bad.push('Seguir: la línea de arriba cortada');
          }
        } else bad.push('sin «Seguir…»');
        await allClose();
        return bad.join(' · ');
      });
      await check('C793 nativo: una descarga que termina lo avisa («Listo: …» o «Error: …», como la web)', async () => {
        await hubOn('link');
        await native.invoke('hub-link');
        await native.keys(typed('https://www.youtube.com/watch?v=avisofinal'));
        if (!(await waitFor('hub-link-result-1', 3000))) { await hubClose(); return 'sin «Descargar …»'; }
        await native.invoke('hub-link-result-1');
        let toast = '';
        for (let i = 0; i < 120 && !toast; i++) {
          toast = (await native.tree()).nodes.map((n) => n.label ?? n.text ?? '').find((s) => /^(Listo|Done|Error)/.test(s)) ?? '';
          if (!toast) await sleep(250);
        }
        await idle();
        await allClose();
        return toast ? '' : 'terminó sin aviso';
      });
      await check('C735 nativo: «Listas · hoy» tiene un renglón por archivo con «Reproducir» / «Mostrar en carpeta»', async () => {
        await showTab('downloads');
        await sleep(300);
        const t = await native.tree();
        const play = t.nodes.find((n) => /^dl-d-\d+-play$/.test(n.id));
        const show = t.nodes.find((n) => /^dl-d-\d+-open$/.test(n.id));
        if (!play || !show) return `faltan (${t.nodes.filter((n) => /^dl-d-/.test(n.id)).map((n) => n.id).join(', ')})`;
        await native.invoke(show.id);  // a test copy never opens Explorer: the answer says «dry»
        await sleep(200);
        await native.invoke(play.id);
        await sleep(400);
        const p = (await native.state()).problems;
        return p.length ? `problemas: ${p.join(' | ')}` : '';
      });
      await check('C734 nativo: Convertir quita un archivo suelto (×) y ofrece «Abrir» / «Mostrar» al terminar', async () => {
        const src = path.dirname(cvPick[0]);
        fs.mkdirSync(src, { recursive: true });
        const bmp = Buffer.alloc(70); bmp.write('BM', 0); bmp.writeUInt32LE(70, 2); bmp.writeUInt32LE(54, 10); bmp.writeUInt32LE(40, 14);
        bmp.writeInt32LE(2, 18); bmp.writeInt32LE(2, 22); bmp.writeUInt16LE(1, 26); bmp.writeUInt16LE(24, 28); bmp.writeUInt32LE(16, 34); bmp.fill(0x80, 54);
        for (const f of cvPick) fs.writeFileSync(f, bmp);
        await showTab('convert');
        // all through the window, as the user (the probe's /engine doesn't take convert_add/clear):
        // «Quitar todo» if C264 left something, then «Agregar archivos…» (the picker answers both)
        if (await waitFor('cv-clear', 1500)) { await native.invoke('cv-clear'); await sleep(300); }
        if (node(await native.tree(), 'cv-f-0')) return '«Quitar todo» no vació la lista';
        await native.invoke('cv-drop-add');
        await waitFor('cv-f-1', 3000);
        const bad = [];
        if (!node(await native.tree(), 'cv-f-1-x')) { bad.push('sin ×'); return bad.join(' · '); }
        await native.invoke('cv-f-1-x');
        await sleep(300);
        if (node(await native.tree(), 'cv-f-1')) bad.push('× no lo quitó');
        await native.invoke('cv-go');
        await idle();
        await sleep(300);
        const made = fs.readdirSync(src).filter((n) => !n.endsWith('.bmp'));
        if (!made.some((n) => n.startsWith('uno.'))) bad.push(`no quedó uno.* (${made.join(', ')})`);
        if (made.some((n) => n.startsWith('dos.'))) bad.push('convirtió el que se quitó');
        if (!(await waitFor('cv-f-0-show', 3000))) bad.push('sin «Mostrar»');
        else {
          await native.invoke('cv-f-0-open');
          await native.invoke('cv-f-0-show');
        }
        if (await waitFor('cv-clear', 1500)) await native.invoke('cv-clear');
        return bad.join(' · ');
      });
      await check('C277 nativo: «Buscar música» › «Álbumes»: un mosaico abre su página, «Bajar todo», «← Resultados»', async () => {
        await hubOn('catalog');
        await native.invoke('hub-query');
        await native.keys(typed('disco'));
        await native.invoke('cat-kind-albums');
        if (!(await waitFor('cat-t-0'))) { const n = await say('hub-note'); await hubClose(); return `sin mosaicos (${n})`; }
        await native.invoke('cat-t-0');
        if (!(await waitFor('cat-page-title'))) { const n = await say('hub-note'); await hubClose(); return `no abrió (${n})`; }
        const bad = [];
        const title = await say('cat-page-title');
        if (title !== 'Disco de prueba') bad.push(`título «${title}»`);
        if (!/2 temas/.test((await say('cat-page-sub')) ?? '')) bad.push(`línea «${await say('cat-page-sub')}»`);
        for (const id of ['cat-0', 'cat-1', 'cat-page-all', 'cat-back']) if (!node(await native.tree(), id)) bad.push(`falta ${id}`);
        await native.invoke('cat-back');
        await sleep(200);
        if (node(await native.tree(), 'cat-page-title')) bad.push('«← Resultados» no volvió');
        await native.invoke('cat-kind-songs');
        await sleep(300);
        await hubClose();
        return bad.join(' · ');
      });
      await check('C106 nativo: si el motor muere, la próxima búsqueda lo vuelve a abrir', async () => {
        const kids = execFileSync('powershell', ['-NoProfile', '-Command', `(Get-CimInstance Win32_Process -Filter "ParentProcessId=${probe.proc.pid}" | Where-Object Name -like 'python*').ProcessId`], { encoding: 'utf8' }).split(/\s+/).filter(Boolean).map(Number);
        if (!kids.length) return 'el motor no estaba abierto (C90 lo abre)';
        for (const k of kids) { try { process.kill(k); } catch { /* gone */ } }
        await sleep(500);
        const r = await native.engine('catalog_search', { q: 'tema', kind: 'songs' }).catch((e) => ({ error: String(e) }));
        return r?.items?.length ? '' : `después de matarlo: ${JSON.stringify(r).slice(0, 200)}`;
      });
      await check('C91 nativo: Spotify fila por fila, con «Otro…» o «Elegir…»', async () => {
        await hubOn('spotify');
        await native.invoke('sp-url');
        await native.keys(typed('https://open.spotify.com/album/1abcdefghijklmnopqrstu'));
        await native.invoke('sp-resolve');
        let st = '';
        for (let i = 0; i < 80; i++) { st = (await say('sp-status')) ?? ''; if (/encontrad/.test(st)) break; await sleep(250); }
        const bad = [];
        if (!/encontrad/.test(st)) bad.push(`estado «${st}» (${await say('hub-note')})`);
        const t = await native.tree();
        for (const id of ['sp-lead', 'sp-0', 'sp-1', 'sp-count', 'sp-download']) if (!node(t, id)) bad.push(`falta ${id}`);
        return bad.join(' · ');
      });
      await check('C113 nativo: con límite diario, «hoy quedan» junto a «Bajar (n)»', async () => {
        await native.engine('media_set_option', { key: 'daily_limit', value: 50 });
        await sleep(400);
        const c = (await say('sp-count')) ?? '';
        await native.engine('media_set_option', { key: 'daily_limit', value: 0 });
        await native.engine('spotify_cancel').catch(() => {});
        await hubClose();
        return /hoy quedan/.test(c) ? '' : `«${c}»`;
      });
      await check('C40 nativo: Wallhaven en grilla; una tilde suma a la selección y «Bajar (1)»', async () => {
        await hubOn('wallhaven');
        // the section searches by itself when it opens (the month's most popular)
        if (!(await waitFor('wh-grid-0', 8000))) await native.invoke('wh-go');
        if (!(await waitFor('wh-grid-0'))) { const n = await say('hub-note'); await hubClose(); return `sin grilla (${n})`; }
        await native.invoke('wh-grid-0');
        await sleep(200);
        const label = await say('wh-download');
        await native.engine('wh_selection', { items: [] });
        await hubClose();
        return label === 'Bajar (1)' ? '' : `«${label}»`;
      });
      await check('C674 nativo: Wallhaven: su propia caja («Buscar por tags…», no la de la música) y las filas llenan el ancho de la sección', async () => {
        const bad = [];
        await hubOn('wallhaven');
        if (!(await waitFor('wh-grid-0', 8000))) await native.invoke('wh-go');
        if (!(await waitFor('wh-grid-0'))) { await hubClose(); return 'sin grilla'; }
        const t = await native.tree();
        const q = node(t, 'wh-q');
        if (!q) bad.push('sin wh-q');
        const go = node(t, 'wh-go')?.bounds;
        // the first row ends where the search row ends (less the scrollbar), not at 640 px
        const tiles = t.nodes.filter((n) => /^wh-grid-\d+$/.test(n.id) && n.visible);
        const y0 = Math.min(...tiles.map((n) => n.bounds.y));
        const right = Math.max(...tiles.filter((n) => Math.abs(n.bounds.y - y0) < 2).map((n) => n.bounds.x + n.bounds.w));
        if (go && right < go.x + go.w - 40) bad.push(`la primera fila termina en ${Math.round(right)}, la búsqueda en ${Math.round(go.x + go.w)}`);
        // C675: the filters in one row (categories, order, screen, «sketchy»)
        await native.invoke('wh-filters-btn');
        if (await waitFor('wh-sort', 3000)) {
          const t2 = await native.tree();
          const ys = ['wh-cat-general', 'wh-sort', 'wh-sketchy'].map((id) => node(t2, id)?.bounds).map((r) => r && r.y + r.h / 2);
          // (a narrow window wraps them, like the web)
          if (t2.window.viewport.w >= 1100 && (ys.some((y) => y === undefined) || Math.max(...ys) - Math.min(...ys) > 6)) bad.push(`filtros en varias filas: ${ys.map(Math.round)}`);
        } else bad.push('sin filtros');
        await native.invoke('wh-filters-btn');
        await hubClose();
        return bad.join(' · ');
      });
      // ---- Wallhaven's wallpapers in Rust (docs/research/2026-11-11-fondos-descargas.md; QA C280–C289): the
      // API and the files from BAKIN_NET_FIXTURES (generated PNGs), the Recycle Bin a folder (BAKIN_FAKE_BIN)
      const whDir = path.join(dlRoot, 'Wallhaven');
      const whFiles = () => { const walk = (d) => (fs.existsSync(d) ? fs.readdirSync(d, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? walk(path.join(d, e.name)) : [path.join(d, e.name)])) : []); return walk(whDir).map((f) => path.basename(f)).filter((n) => n.startsWith('wallhaven-')).sort(); };
      const whSearch = async () => (await native.engine('wallhaven_search', { filters: { q: '' }, page: 1 })).items;
      const whWait = async (pred, ms = 20000) => { for (let t = 0; t < ms; t += 250) { if (pred(whFiles())) return true; await sleep(250); } return false; };
      const whPath = (name) => { const walk = (d) => fs.readdirSync(d, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? walk(path.join(d, e.name)) : [path.join(d, e.name)])); return walk(whDir).find((p) => path.basename(p) === name); };
      const whPick = async (ids) => {
        await hubOn('wallhaven');
        await waitFor('wh-grid-0', 8000);
        for (const i of ids) await native.invoke(`wh-grid-${i}`);
        await sleep(300);
      };
      await check('C280 nativo: un fondo elegido baja en «Original» a Wallhaven, con sus tags; la tarjeta dice «Ya la tienes: Original»', async () => {
        await whPick([0, 1]);
        const sel = (await native.engine('wh_selection')).items.map((i) => i.id);
        if (sel.join() !== 'fake0,fake1') { await hubClose(); return `selección ${sel}`; }
        await native.invoke('wh-download');
        await sleep(400);
        await hubClose();
        if (!(await whWait((f) => f.includes('wallhaven-fake0.png') && f.includes('wallhaven-fake1.png')))) return `archivos: ${whFiles()}`;
        await idle();
        const bad = [];
        const meta = fs.readFileSync(path.join(whDir, '.bakin-meta.json'), 'utf8');
        if (!meta.includes('prueba')) bad.push('sin tags');
        const it = (await whSearch()).find((i) => i.id === 'fake0');
        if (JSON.stringify(it?.have_sizes) !== '["original"]') bad.push(`marcas ${JSON.stringify(it?.have_sizes)}`);
        if ((await native.engine('wh_selection')).items.length) bad.push('la selección no se vació al bajar');
        return bad.join(' · ');
      });
      await check('C281 nativo: otra medida del mismo fondo no pregunta y conviven los dos archivos', async () => {
        const r = await native.engine('wh_queue', { wants: [{ id: 'fake0', size: '1920x1080' }], on_exists: 'ask', label: 'Medidas' });
        if (!r.ok) return `wh_queue: ${JSON.stringify(r)}`;
        if (!(await whWait((f) => f.some((n) => /^wallhaven-fake0-1920x1080\./.test(n))))) return `archivos: ${whFiles()}`;
        await idle();
        return whFiles().includes('wallhaven-fake0.png') ? '' : 'se perdió el original';
      });
      await check('C282 nativo: la misma medida pregunta «Ya tienes este fondo en Original. ¿Reemplazarlo?»; «No» no toca nada; «Reemplazar» manda el anterior a la Papelera y conserva los tags', async () => {
        const bin = binDir;
        const before = fs.statSync(whPath('wallhaven-fake0.png')).mtimeMs;
        await whPick([0]);
        await native.invoke('wh-download');
        if (!(await waitFor('wh-ask-text', 5000))) { await hubClose(); return 'no preguntó'; }
        const bad = [];
        const q = await say('wh-ask-text');
        if (q !== 'Ya tienes este fondo en Original. ¿Reemplazarlo?') bad.push(`pregunta «${q}»`);
        await native.invoke('wh-ask-no');
        await sleep(600);
        if (fs.statSync(whPath('wallhaven-fake0.png')).mtimeMs !== before) bad.push('«No» lo cambió');
        await native.invoke('wh-download');
        if (!(await waitFor('wh-ask-replace', 5000))) bad.push('no volvió a preguntar');
        else await native.invoke('wh-ask-replace');
        await sleep(500);
        await hubClose();
        await idle();
        const binned = fs.existsSync(bin) ? JSON.stringify(fs.readdirSync(bin, { recursive: true })) : '';
        if (!/\$R[^"]*\.png/.test(binned)) bad.push(`el anterior no está en la Papelera (${binned.slice(0, 120)})`);
        if (!fs.readFileSync(path.join(whDir, '.bakin-meta.json'), 'utf8').includes('prueba')) bad.push('se perdieron los tags');
        return bad.join(' · ');
      });
      await check('C283 nativo: una tanda con 2 repetidas pregunta una sola vez; «Saltear esas» baja solo la nueva', async () => {
        await whPick([0, 1, 2]);
        await native.invoke('wh-download');
        if (!(await waitFor('wh-ask-skip', 5000))) { await hubClose(); return 'no preguntó'; }
        const q = await say('wh-ask-text');
        await native.invoke('wh-ask-skip');
        await sleep(500);
        await hubClose();
        const ok = await whWait((f) => f.includes('wallhaven-fake2.png'));
        await idle();
        const bad = [];
        if (q !== '2 ya las tienes en esa medida.') bad.push(`pregunta «${q}»`);
        if (!ok) bad.push('no bajó la nueva');
        return bad.join(' · ');
      });
      await check('C284 nativo: «Elegir una por una» reemplaza solo las que quedan prendidas', async () => {
        const r = await native.engine('wh_queue', { wants: [{ id: 'fake1', size: 'original' }, { id: 'fake2', size: 'original' }], on_exists: 'each', skip: [1] });
        if (!r.ok || r.queued !== 1) return JSON.stringify(r);
        await idle();
        return '';
      });
      await check('C285 nativo: borrado desde afuera vuelve a ser descargable; copiado a mano con su id cuenta como «Ya la tienes»', async () => {
        const bad = [];
        const walk = (d) => fs.readdirSync(d, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? walk(path.join(d, e.name)) : [path.join(d, e.name)]));
        for (const f of walk(whDir).filter((p) => path.basename(p).startsWith('wallhaven-fake2'))) fs.unlinkSync(f);
        fs.copyFileSync(path.join(fx, 'wallhaven-fake5.png'), path.join(whDir, 'wallhaven-fake5.png'));
        const items = await whSearch();
        if (items.find((i) => i.id === 'fake2')?.have) bad.push('fake2 sigue «ya la tienes»');
        if (JSON.stringify(items.find((i) => i.id === 'fake5')?.have_sizes) !== '["original"]') bad.push('la copiada a mano no cuenta');
        // its tags come later, by themselves (rate-limited; the API's answers are the fixtures)
        let tagged = false;
        for (let i = 0; i < 40 && !tagged; i++) { await sleep(250); tagged = /wallhaven-fake5\.png[^}]*prueba/.test(fs.readFileSync(path.join(whDir, '.bakin-meta.json'), 'utf8')); }
        if (!tagged) bad.push('la copiada a mano no recibió sus tags');
        return bad.join(' · ');
      });
      await check('C286 nativo: borrar varias a la vez y un solo «Deshacer» las trae', async () => {
        const walk = (d) => fs.readdirSync(d, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? walk(path.join(d, e.name)) : [path.join(d, e.name)]));
        const two = walk(whDir).filter((p) => /wallhaven-fake[01]\.png$/.test(p));
        const r = await native.engine('wh_delete', { paths: two });
        const bad = [];
        if (r.deleted?.length !== 2) bad.push(`borró ${JSON.stringify(r)}`);
        if ((await whSearch()).find((i) => i.id === 'fake1')?.have_sizes?.includes('original')) bad.push('sigue figurando');
        const u = await native.engine('wh_undo_delete', { paths: r.deleted ?? [] });
        if (u.restored !== 2) bad.push(`deshacer: ${JSON.stringify(u)}`);
        if (!two.every((p) => fs.existsSync(p))) bad.push('no volvieron');
        return bad.join(' · ');
      });
      await check('C287 nativo: 3840×2160 de un original más chico guarda el original y lo dice', async () => {
        const r = await native.engine('wh_queue', { wants: [{ id: 'fake3', size: '3840x2160' }], on_exists: 'ask' });
        if (!r.ok) return JSON.stringify(r);
        await idle();
        const files = whFiles();
        if (!files.includes('wallhaven-fake3.png')) return `archivos: ${files}`;
        await showTab('downloads');
        await sleep(300);
        const t = await native.tree();
        return /más chica que lo pedido/i.test(JSON.stringify(t)) ? '' : `Descargas no dice «más chica que lo pedido»: ${t.nodes.filter((n) => /^dl-d-/.test(n.id)).map((n) => n.text ?? n.label).join(' | ').slice(0, 300)}`;
      });
      await check('C288 nativo: la selección sigue después de reiniciar: medida por fila y para todas, aviso de recorte (21:9 a 16:9), total, «Vaciar»', async () => {
        await native.engine('wh_selection', { items: [{ id: 'fake4', width: 3440, height: 1440, file_size: 2000000, size: '1920x1080', mode: 'fill' }, { id: 'fake6', width: 1920, height: 1080, file_size: 1000000, size: 'original', mode: 'fill' }] });
        // it outlives Bakin: closed and opened again
        await close();
        Object.assign(process.env, { BAKIN_QUEUE: 'rust', BAKIN_FAKE_YTDLP: fakeYt, ...hubEnv });
        await open('dl', []);
        delete process.env.BAKIN_QUEUE; delete process.env.BAKIN_FAKE_YTDLP;
        for (const k of Object.keys(hubEnv)) delete process.env[k];
        if (!probe) return 'no volvió a abrir';
        await hubOn('wallhaven');
        await waitFor('wh-sel-open', 5000);
        await native.invoke('wh-sel-open');
        if (!(await waitFor('whsel-0-info', 5000))) { const s = await native.engine('wh_selection'); await hubClose(); return `sin el panel (${s.items.length} en la selección)`; }
        const t = await native.tree();
        const bad = [];
        for (const id of ['whsel-0-size', 'whsel-0-mode', 'whsel-0-x', 'whsel-1-info', 'whsel-all-size', 'whsel-total', 'whsel-download', 'whsel-empty']) if (!node(t, id)) bad.push(`falta ${id}`);
        if (!/recorta \d+ %/.test((await say('whsel-0-crop')) ?? '')) bad.push('sin aviso de recorte');
        if (node(t, 'whsel-1-crop')) bad.push('aviso de más');
        if (!/2 elegidas · ~/.test((await say('whsel-total')) ?? '')) bad.push(`total «${await say('whsel-total')}»`);
        await native.invoke('whsel-1-x');
        await sleep(300);
        if ((await native.engine('wh_selection')).items.length !== 1) bad.push('✕ no la quitó');
        await native.invoke('whsel-empty');
        await sleep(300);
        if ((await native.engine('wh_selection')).items.length) bad.push('«Vaciar» no vació');
        await hubClose();
        return bad.join(' · ');
      });
      await check('C289 nativo: «Carpeta de datos»: «Mover…» copia todo y la usa desde el próximo arranque; «Volver a la carpeta de siempre» lo deshace', async () => {
        await native.action('bakin::OpenDataFolder');
        if (!(await waitFor('dlg-data', 5000))) return 'no abrió';
        const bad = [];
        if ((await say('data-path')) !== dlHome) bad.push(`dice «${await say('data-path')}»`);
        await native.invoke('data-move');
        for (let i = 0; i < 40 && !/Listo/.test((await say('data-note')) ?? ''); i++) await sleep(250);
        const dest = path.join(work, 'datos-nuevos');
        if (!/Listo/.test((await say('data-note')) ?? '')) bad.push(`«${await say('data-note')}»`);
        if (!fs.existsSync(path.join(dest, 'ui-settings.json'))) bad.push('no copió los ajustes');
        if (fs.readFileSync(path.join(dlHome, 'redirect.txt'), 'utf8') !== dest) bad.push('redirect.txt no apunta a la nueva');
        if (!node(await native.tree(), 'data-restore')) bad.push('sin «Volver a la carpeta de siempre»');
        else {
          await native.invoke('data-restore');
          await sleep(500);
          if (fs.existsSync(path.join(dlHome, 'redirect.txt'))) bad.push('«Volver» no lo deshizo');
        }
        const before = (await native.state()).focused;
        await native.keys('escape');
        await sleep(200);
        if ((await native.state()).dialogs.includes('dlg-data')) bad.push(`Esc no cierra (foco en ${before})`);
        return bad.join(' · ');
      });
      await check('C291 nativo: Configuración › General › «Mover…» abre «Carpeta de datos»; Esc la cierra y vuelve a Configuración', async () => {
        // tall enough for General's last rows (the data folder sits at its end)
        await native.resize(1100, 1000);
        await native.invoke('btn-settings');
        if (!(await waitFor('set-nav-general', 5000))) return `sin Configuración: ${JSON.stringify((await native.state()).dialogs)}`;
        await native.invoke('set-nav-general');
        if (!(await waitFor('data-dir-move', 5000))) { await native.keys('escape'); return 'sin «Mover…»'; }
        const bad = [];
        if (node(await native.tree(), 'data-dir-move')?.enabled === false) bad.push('«Mover…» deshabilitado');
        else {
          await native.invoke('data-dir-move');
          if (!(await waitFor('dlg-data', 5000))) bad.push('no abrió «Carpeta de datos»');
          await native.keys('escape');
          await sleep(300);
          const d = (await native.state()).dialogs;
          if (d.includes('dlg-data')) bad.push('Esc no la cerró');
          if (!d.includes('settings')) bad.push('se cerró también Configuración');
        }
        for (let i = 0; i < 3 && (await native.state()).dialogs.length; i++) { await native.keys('escape'); await sleep(200); }
        await native.resize(1100, 720);
        return bad.join(' · ');
      });
      await check('C292 nativo: Cuentas › Wallhaven: guardar y olvidar la cuenta pasa por el motor, y la respuesta nunca trae la clave', async () => {
        const secret = 'zzWHkeySMOKEzz';
        const bad = [];
        const r = await native.engine('wallhaven_account_set', { user: 'no válido!', key: secret });
        if (r.ok !== false || r.field !== 'user') bad.push(`usuario inválido: ${JSON.stringify(r).slice(0, 120)}`);
        const c = await native.engine('wallhaven_account_clear');
        if (!c.ok || c.key !== false) bad.push(`olvidar: ${JSON.stringify(c).slice(0, 120)}`);
        const all = JSON.stringify(r) + JSON.stringify(c) + JSON.stringify(await native.state()) + fs.readFileSync(path.join(work, 'dl-out.txt'), 'utf8');
        if (all.includes(secret)) bad.push('la clave aparece en la sonda o en la salida');
        return bad.join(' · ');
      });
      await check('C278 nativo: Wallhaven con sus filtros: categorías, orden, pantalla (monitores de la copia), «Filtros · n», «Más»', async () => {
        await hubOn('wallhaven');
        await waitFor('wh-grid-0', 8000);
        await native.invoke('wh-filters-btn');
        if (!(await waitFor('wh-cat-anime', 3000))) { await hubClose(); return 'los filtros no se abren'; }
        const bad = [];
        const t = await native.tree();
        for (const id of ['wh-cat-general', 'wh-cat-people', 'wh-sort', 'wh-for', 'wh-sketchy', 'wh-status']) if (!node(t, id)) bad.push(`falta ${id}`);
        await native.invoke('wh-cat-anime');
        await sleep(600);
        const label = (await say('wh-filters-btn')) ?? '';
        if (label !== 'Filtros · 1') bad.push(`el botón dice «${label}»`);
        const mons = await native.engine('wallpaper_monitors');
        if (mons?.monitors?.length !== 2 || mons.monitors[1].ratio !== '9x16') bad.push(`monitores ${JSON.stringify(mons).slice(0, 120)}`);
        await native.invoke('wh-cat-anime');
        await sleep(400);
        await hubClose();
        return bad.join(' · ');
      });
      await check('C273 nativo: las miniaturas pasan por la caché en disco del shell (solo imágenes, solo hosts conocidos)', async () => {
        const urls = ['https://i.ytimg.com/vi/x/cover1.png', 'https://i.ytimg.com/vi/x/page.jpg', 'https://evil.example/cover1.png'];
        const r = await native.engine('catalog_thumbs', { urls });
        const got = Object.keys(r?.thumbs ?? {});
        const dir = path.join(dlHome, 'cache', 'remote');
        const files = fs.existsSync(dir) ? fs.readdirSync(dir) : [];
        if (got.length !== 1 || got[0] !== urls[0]) return `miniaturas: ${JSON.stringify(got)}`;
        return files.length === 1 && files[0].endsWith('.png') ? '' : `en la caché: ${files}`;
      });
      // ---- B3: the web smoke's Wallhaven checks with their numbers (QA C47, C49, C52), natively
      const gets = () => { try { return fs.readFileSync(path.join(fx, 'gets.jsonl'), 'utf8').split('\n').filter(Boolean).map((l) => JSON.parse(l)); } catch { return []; } };
      const until = async (f, ms = 4000) => { for (let i = 0; i < ms / 100; i++) { const v = await f(); if (v) return v; await sleep(100); } return null; };
      await check('C49 nativo: la grilla de Wallhaven pide la miniatura chica (la grande solo en pantallas densas); «Ver grande» pide el archivo entero solo si te quedas', async () => {
        const bad = [];
        await hubOn('wallhaven');
        if (!(await waitFor('wh-grid-0', 8000))) await native.invoke('wh-go');
        if (!(await waitFor('wh-grid-0', 8000))) { await hubClose(); return 'sin grilla'; }
        await sleep(600);
        const t = await native.tree();
        const dense = t.window.scale > 300 / 220;
        const thumbs = gets().map((g) => g.url).filter((u) => /th\.wallhaven\.cc/.test(u));
        if (!thumbs.length) bad.push('no se pidió ninguna miniatura');
        if (dense ? thumbs.some((u) => /\/small\//.test(u)) : thumbs.some((u) => /\/lg\//.test(u))) bad.push(`a escala ${t.window.scale} pidió ${[...new Set(thumbs.map((u) => u.split('/')[3]))]}`);
        // C52: the hub's glass is the light one (refraction under it dropped the grid to ~20 fps)
        const panel = (await native.state()).published?.panel;
        if (panel?.kind === 'dialog' && panel.drawn === 'refract') bad.push(`«Descargar» con refracción: ${JSON.stringify(panel)}`);
        // «Ver grande» (⤢): the picture big at once; the full file only after staying on it
        const full = () => gets().filter((g) => /w\.wallhaven\.cc\/full\//.test(g.url));
        const n0 = full().length;
        await native.invoke('wh-grid-1-zoom');
        if (!(await waitFor('wh-preview', 3000))) { await hubClose(); return [...bad, '⤢ no abre la vista grande'].join(' · '); }
        if (!/1920×1080|1920x1080/.test((await say('wh-preview-info')) ?? '')) bad.push(`la vista grande dice «${await say('wh-preview-info')}»`);
        await native.invoke('wh-preview-close');  // a flick: gone before the full file is asked
        await sleep(900);
        if (full().length !== n0) bad.push('pidió el archivo entero de una que solo pasó');
        await native.mouse('wh-grid-2', 'double');
        if (!(await waitFor('wh-preview', 3000))) bad.push('el doble clic no abre la vista grande');
        else {
          if (!(await until(async () => full().length > n0, 3000))) bad.push('quedándose no pidió el archivo entero');
          if ((await native.engine('wh_selection')).items.length) bad.push('el doble clic dejó el fondo elegido');
          await native.invoke('wh-preview-pick');
          if (!(await until(async () => (await native.engine('wh_selection')).items.some((i) => i.id === 'fake2'), 3000))) bad.push('«Elegir» no lo sumó');
          if (!/Quitar/.test((await say('wh-preview-pick')) ?? '')) bad.push(`elegido, el botón dice «${await say('wh-preview-pick')}»`);
          await native.invoke('wh-preview-pick');  // «Quitar»: as it was
          await until(async () => !(await native.engine('wh_selection')).items.length, 3000);
          await native.keys('escape');
          if (node(await native.tree(), 'wh-preview')) bad.push('Esc no vuelve a la grilla');
        }
        await native.engine('wh_selection', { items: [] });
        await hubClose();
        return bad.join(' · ');
      });
      await check('C47 nativo: Wallhaven sin clave: la clave es un campo de contraseña, sin «Mis colecciones»; ⋯ «Elegir todos» y «Seguir esta búsqueda…» (cada tanto, en su carpeta)', async () => {
        const bad = [];
        await hubOn('wallhaven');
        if (!(await waitFor('wh-grid-0', 8000))) { await hubClose(); return 'sin grilla'; }
        if (node(await native.tree(), 'wh-mine')) bad.push('«Mis colecciones» sin clave');
        await native.invoke('wh-follow');
        if (!(await waitFor('wh-follow-menu', 2000))) { await hubClose(); return [...bad, '⋯ no abre su menú'].join(' · '); }
        // the ones you already have (downloaded by C28x) stay out of «Elegir todos»
        const shown = (await native.engine('wallhaven_search', { filters: { q: '' }, page: 1 })).items ?? [];
        const free = shown.filter((i) => !i.have).map((i) => i.id).sort();
        await native.invoke('wh-all');
        const sel = async () => (await native.engine('wh_selection')).items;
        const picked = ((await until(async () => { const x = await sel(); return x.length >= free.length ? x : null; }, 3000)) ?? (await sel())).map((i) => i.id).sort();
        if (picked.join() !== free.join()) bad.push(`«Elegir todos»: ${picked.length} de ${free.length} sin las que ya tienes (${picked.filter((x) => !free.includes(x))})`);
        await native.invoke('wh-follow');
        await waitFor('wh-follow-menu', 2000);
        if (!/Ninguno/.test((await say('wh-all')) ?? '')) bad.push(`con todas elegidas dice «${await say('wh-all')}»`);
        await native.invoke('wh-all');
        if (!(await until(async () => (await sel()).length === 0, 3000))) bad.push('«Ninguno» no las sacó');
        await native.invoke('wh-follow');
        await waitFor('wh-follow-menu', 2000);
        await native.invoke('wh-follow-search');
        if (!(await waitFor('follow-dialog', 3000))) { await hubClose(); return [...bad, '«Seguir esta búsqueda…» no abre «Seguir»'].join(' · '); }
        const t = await native.tree();
        if (node(t, 'fw-preset-row') || node(t, 'fw-new')) bad.push('el «Seguir» de Wallhaven muestra preset o «solo lo nuevo»');
        if (!/en Wallhaven/.test((await say('fw-lead')) ?? '')) bad.push(`dice «${await say('fw-lead')}»`);
        await native.invoke('fw-every-168');
        await native.invoke('fw-go');
        const follows = await until(async () => { try { return JSON.parse(fs.readFileSync(path.join(dlHome, 'follows.json'), 'utf8')).follows.filter((f) => f.kind === 'wallhaven'); } catch { return null; } }, 4000);
        const f = follows?.[0];
        if (!f || f.job?.type !== 'search' || f.every_hours !== 168 || !/^Wallhaven: /.test(f.title ?? '')) bad.push(`follows.json: ${JSON.stringify(follows)}`);
        // the same search again: «Ya la sigues.»
        const again = await native.engine('wallhaven_follow', { job: f?.job ?? {}, every_hours: 24 });
        if (again.ok !== false || !/Ya la sigues/.test(again.error ?? '')) bad.push(`la misma dos veces: ${JSON.stringify(again)}`);
        const ids = await native.engine('wallhaven_follow', { job: { type: 'ids', ids: ['fake1'] } });
        if (ids.ok !== false) bad.push('siguió una lista de fondos sueltos');
        await allClose();
        // the first ones come now (from the saved page and the fixtures): done before the next checks
        await idle(30000);
        try {
          const all = JSON.parse(fs.readFileSync(path.join(dlHome, 'follows.json'), 'utf8'));
          all.follows = all.follows.filter((x) => x.kind !== 'wallhaven');
          fs.writeFileSync(path.join(dlHome, 'follows.json'), JSON.stringify(all));
        } catch { /* nothing to undo */ }
        // the account: the key is a password field, never filled back
        await allClose();
        await native.invoke('btn-settings');
        if (await waitFor('set-nav-accounts', 4000)) await native.invoke('set-nav-accounts');
        await waitFor('wh-key', 3000);
        const kt = await native.tree();
        // a PasswordField: masked, with its eye to check what you pasted
        if (!node(kt, 'wh-key')) bad.push('sin el campo de la clave');
        else if (!node(kt, 'wh-key-reveal')) bad.push('la clave no es un campo de contraseña (sin «Mostrar la clave»)');
        if ((node(kt, 'wh-key')?.text ?? '') !== '') bad.push('la clave aparece escrita');
        await allClose();
        return bad.join(' · ');
      });
      await check('C14 nativo: convertir una imagen generada a PNG deja el original', async () => {
        const src = path.join(work, 'convertir');
        const r = await native.engine('convert_start', { paths: [path.join(src, 'muestra.bmp')], options: { target: 'png' } });
        if (!r?.ok) return `convert_start: ${JSON.stringify(r)}`;
        await idle();
        return fs.existsSync(path.join(src, 'muestra.png')) && fs.existsSync(path.join(src, 'muestra.bmp')) ? '' : 'falta muestra.png o el original';
      });
      await check('C92 nativo: bajar no salta a Descargas; el anillo muestra el progreso', async () => {
        await native.invoke('view-music');
        await hubOn('link');
        await native.invoke('hub-link');
        await native.keys(typed('https://www.youtube.com/watch?v=slowslowsl2'));
        await waitFor('hub-link-result-1', 3000);
        await native.invoke('hub-link-result-1');
        const bad = [];
        if (!(await waitFor('tb-progress', 8000))) bad.push('sin anillo');
        if ((await say('lib-title')) === 'Descargas') bad.push('saltó a Descargas');
        await hubClose();
        await native.engine('cancel');
        await idle(10000);
        return bad.join(' · ');
      });
      await check('C1005 nativo: la bandeja tiene un solo ítem de descargas que dice lo que hará (ninguno sin nada que pausar) y hace lo que dice', async () => {
        const bad = [];
        const sysc = async (method, params = {}) => (await call('POST', '/system', { method, params })).result;
        const tray = async () => (await native.state()).published?.tray;
        const item = async (id) => (await tray())?.items?.find((i) => i.id === id);
        const wait = async (f) => { for (let i = 0; i < 60; i++) { if (await f()) return true; await sleep(150); } return false; };
        await native.engine('cancel');
        await native.engine('resume_queue');
        await idle(10000);
        if (!(await wait(async () => !(await item('downloads'))))) bad.push(`con la cola vacía hay ítem de descargas: ${JSON.stringify(await item('downloads'))}`);
        const t0 = await tray();
        if (t0?.items?.some((i) => i.id === 'pause' || i.id === 'resume')) bad.push('siguen «Pausar» y «Reanudar» a la vez');
        for (const i of t0?.items ?? []) if (!i.enabled) bad.push(`gris: ${i.id}`);
        await native.engine('start', { mode: 'download', url: 'https://www.youtube.com/watch?v=slowslowslo', options: { preset: 'bimusic' } });
        if (!(await wait(async () => (await item('downloads'))?.text === 'Pausar descargas'))) bad.push(`bajando: ${JSON.stringify(await item('downloads'))}`);
        await sysc('tray_click', { item: 'downloads' });
        if (!(await wait(async () => (await queue()).paused))) bad.push('«Pausar descargas» no pausó la cola');
        if (!(await wait(async () => (await item('downloads'))?.text === 'Reanudar descargas'))) bad.push(`pausada: ${JSON.stringify(await item('downloads'))}`);
        await sysc('tray_click', { item: 'downloads' });
        if (!(await wait(async () => !(await queue()).paused))) bad.push('«Reanudar descargas» no la reanudó');
        await native.engine('cancel');
        await idle(10000);
        if (!(await wait(async () => !(await item('downloads'))))) bad.push(`con la cola vacía otra vez quedó: ${JSON.stringify(await item('downloads'))}`);
        if ((await queue()).paused) { bad.push('quedó pausada'); await native.engine('resume_queue'); }
        return bad.join(' · ');
      });
      await check('C54 nativo: la pausa por YouTube dice por qué y no ofrece «Seguir ahora»', async () => {
        await hubClose();  // whatever an earlier check left open
        await native.engine('start', { mode: 'download', url: 'https://www.youtube.com/watch?v=botbotbot22', options: { preset: 'bimusic' } });
        for (let i = 0; i < 80 && !(await queue()).paused; i++) await sleep(250);
        await showTab('downloads');
        await sleep(300);
        const t = await native.tree();
        const bad = [];
        if (!node(t, 'dl-banner')) bad.push('sin aviso');
        else if (!/\S/.test(node(t, 'dl-banner').label ?? '')) bad.push('el aviso no dice por qué');
        if (node(t, 'dl-banner-go')) bad.push('ofrece «Seguir ahora» tras el freno de YouTube');
        await native.engine('cancel');
        await native.engine('resume_queue');
        await idle(5000);
        return bad.join(' · ');
      });
      await check('C51 nativo: una pausa de YouTube (límite diario) frena solo música y video: Wallhaven entra y sigue', async () => {
        // 0.13 review: ~4000 liked songs waiting for tomorrow's limit kept Wallhaven out of the queue
        const bad = [];
        await native.engine('pause_queue', { reason: 'Se llegó al límite diario (prueba).', until: Date.now() / 1000 + 3600, scope: 'media' });
        const q = await queue();
        if (!q.paused || q.scope !== 'media') bad.push(`la pausa no quedó solo para música y video: ${JSON.stringify({ paused: q.paused, scope: q.scope })}`);
        // a Wallhaven job goes in and is not held (its own lane)
        const r = await native.engine('wallhaven_download', { job: { type: 'ids', ids: ['fake5'], label: 'C51' } });
        if (!r?.ok) bad.push(`Wallhaven no entró: ${JSON.stringify(r)}`);
        const lane = (await queue()).lanes;
        await idle(20000);
        if ((await queue()).total) bad.push(`Wallhaven quedó esperando detrás de la pausa: ${JSON.stringify(lane)}`);
        await native.engine('resume_queue');
        return bad.join(' · ');
      });
      await check('C97 nativo: cada seguido dice qué trajo su última revisión', async () => {
        await showTab('downloads');
        const line = (await say('fl-0-line')) ?? '';
        return /2 nuevos · 1 ya estaba · 1 falló \(El video es privado\.\)/.test(line) ? '' : `«${line}»`;
      });
      await check('C108 nativo: Descargas es una lista con su lateral y el registro plegado', async () => {
        const bad = [];
        const t = await native.tree();
        for (const id of ['side-downloads', 'dl-sum', 'dl-settings', 'dl-card', 'fl-card', 'fl-title', 'dl-log-toggle']) if (!node(t, id)) bad.push(`falta ${id}`);
        if (node(t, 'dl-log')) bad.push('el registro abierto de entrada');
        return bad.join(' · ');
      });
      await check('C275 nativo: «Revisar» un seguido baja lo nuevo y anota la revisión', async () => {
        const before = JSON.parse(fs.readFileSync(path.join(dlHome, 'follows.json'), 'utf8')).follows[0].last_check;
        await hubClose();
        await showTab('downloads');
        await waitFor('fl-0-check', 5000);
        await native.invoke('fl-0-check');
        await sleep(1000);
        await idle(30000);
        const after = JSON.parse(fs.readFileSync(path.join(dlHome, 'follows.json'), 'utf8')).follows[0].last_check;
        return after > before ? '' : 'no anotó la revisión';
      });
      await check('C121 nativo: yt-dlp recibe la guarda de nombres hostiles y todo queda en su carpeta', async () => {
        const args = fs.readFileSync(path.join(dlRoot, 'Música', 'fake-args.txt'), 'utf8');
        const bad = [];
        if (!args.includes('--windows-filenames')) bad.push('sin --windows-filenames');
        if (!args.includes('--replace-in-metadata')) bad.push('sin --replace-in-metadata');
        const walk = (d) => fs.readdirSync(d, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? walk(path.join(d, e.name)) : [path.join(d, e.name)]));
        for (const f of walk(work).filter((f) => f.endsWith('.wav') && /Tema de prueba/.test(f))) if (!f.startsWith(dlRoot)) bad.push(`afuera: ${path.relative(work, f)}`);
        return bad.join(' · ');
      });
      await check('C274 nativo: la cola terminó sin mirar Bakin → aviso de Windows (en la copia, a un archivo)', async () => {
        const f = path.join(dlHome, 'notifications.jsonl');
        if (!fs.existsSync(f)) return 'sin avisos';
        const lines = fs.readFileSync(f, 'utf8').trim().split('\n').map((l) => JSON.parse(l));
        return lines.some((l) => l.title === 'Bakin terminó' && l.aumid === 'dev.bakin.desktop') ? '' : JSON.stringify(lines).slice(0, 200);
      });
      await check('C270 nativo: Herramientas instala yt-dlp de «GitHub» (archivos guardados), con su SHA-256', async () => {
        const real = path.join(process.env.LOCALAPPDATA || '', 'bakin', 'tools');
        const stamp = (d) => (fs.existsSync(d) ? fs.readdirSync(d).map((n) => `${n}:${fs.statSync(path.join(d, n)).mtimeMs}`).join('|') : '');
        const realBefore = stamp(real);
        const r = await native.engine('tools_install', { names: ['yt-dlp'] });
        if (!r?.ok) return `tools_install: ${JSON.stringify(r)}`;
        const exe = path.join(dlHome, 'tools', 'yt-dlp', 'yt-dlp.exe');
        const stateFile = path.join(dlHome, 'tools', 'state.json');
        for (let i = 0; i < 80 && !(fs.existsSync(stateFile) && fs.readFileSync(stateFile, 'utf8').includes('sha256')); i++) await sleep(250);
        await sleep(300);
        const bad = [];
        if (!fs.existsSync(exe)) bad.push('no quedó tools/yt-dlp/yt-dlp.exe en la copia');
        else if (sha256(fs.readFileSync(exe)) !== sha256(ytdlpFixture)) bad.push('otro archivo');
        const st = JSON.parse(fs.readFileSync(path.join(dlHome, 'tools', 'state.json'), 'utf8'));
        if (st['yt-dlp']?.sha256 !== sha256(ytdlpFixture)) bad.push('state.json sin el SHA-256');
        if (fs.readdirSync(path.join(dlHome, 'tools')).some((n) => n.endsWith('.download') || n.endsWith('.old'))) bad.push('quedaron restos');
        if (stamp(real) !== realBefore) bad.push('se tocó la carpeta de herramientas del usuario');
        // Herramientas from Configuración › Descargas this time (its own dialog, like the web's)
        await hubClose();
        await native.invoke('btn-settings');
        await waitFor('set-nav-downloads', 5000);
        await native.invoke('set-nav-downloads');
        await waitFor('btn-set-tools', 5000);
        await native.invoke('btn-set-tools');
        await waitFor('tl-yt-dlp-meta', 5000);
        const meta = (await say('tl-yt-dlp-meta')) ?? '';
        const dialogs = (await native.state()).dialogs;
        await hubClose();
        if (!meta) bad.push(`diálogos: ${JSON.stringify(dialogs)}; ${(await native.state()).published?.main?.log?.slice(-4)}`);
        if (!/administrada por Bakin/.test(meta)) bad.push(`Herramientas dice «${meta}»`);
        return bad.join(' · ');
      });
      // bakin-catalog (β B4, C511–C513): the engine is only the catalogue; the shell marks «have»,
      // queues the links and says what happened. The 429 goes last: it stops this copy's catalogue
      await check('C511 nativo: «Buscar música» sin resultados dice qué probar; el mismo tema de otra fuente se marca, no se esconde', async () => {
        const bad = [];
        const none = await native.engine('catalog_search', { q: 'zzqx nada', kind: 'albums' });
        if (!none.ok || none.items.length || !/Temas/.test(none.hint ?? '')) bad.push(`sin resultados: ${JSON.stringify(none).slice(0, 160)}`);
        const two = await native.engine('catalog_search', { q: 'marea', kind: 'songs' });
        if (two.items?.length !== 2 || two.items[1].same_as !== 'eeeeeeeeeee' || two.items[0].same_as) bad.push(`el mismo tema: ${JSON.stringify(two.items).slice(0, 200)}`);
        if (two.items?.some((c) => typeof c.have !== 'boolean')) bad.push('las tarjetas no dicen si ya lo tienes');
        return bad.join(' · ');
      });
      await check('C512 nativo: «Bajar» varias a la vez: el mismo enlace va una vez y la respuesta lo dice', async () => {
        const items = [{ kind: 'song', id: 'eeeeeeeeeee' }, { kind: 'song', id: 'eeeeeeeeeee' }, { kind: 'song', id: 'fffffffffff', same_as: 'eeeeeeeeeee' }];
        const r = await native.engine('catalog_download', { items, preset: 'bimusic' });
        const bad = [];
        if (r.queued !== 2) bad.push(`en cola ${r.queued}: ${r.message ?? r.error}`);
        if (!/estaba dos veces/.test(r.message ?? '') || !/otra versión/.test(r.message ?? '')) bad.push(`dice «${r.message}»`);
        return bad.join(' · ');
      });
      await check('C513 nativo: un 429 de YouTube para el catálogo una hora, aunque el motor se cierre y vuelva', async () => {
        const r = await native.engine('catalog_search', { q: 'bloqueo', kind: 'songs' });
        if (r.ok !== false || !r.blocked || !(r.until > Date.now() / 1000 + 3000)) return `el 429: ${JSON.stringify(r).slice(0, 160)}`;
        const kids = execFileSync('powershell', ['-NoProfile', '-Command', `(Get-CimInstance Win32_Process -Filter "ParentProcessId=${probe.proc.pid}" | Where-Object Name -like 'python*').ProcessId`], { encoding: 'utf8' }).split(/\s+/).filter(Boolean).map(Number);
        for (const k of kids) { try { process.kill(k); } catch { /* gone */ } }
        await sleep(500);
        const again = await native.engine('catalog_search', { q: 'marea', kind: 'albums' }).catch((e) => ({ error: String(e) }));
        return again.blocked ? '' : `un motor nuevo volvió a preguntar: ${JSON.stringify(again).slice(0, 160)}`;
      });
      // ---- B3: the cookies' checks of the web smoke (QA C83, C129), natively
      const toastsNow = async () => (await native.state()).published?.music?.toasts ?? [];
      await check('C83 nativo: cookies.txt a la bóveda de Bakin (cifradas): Cuentas lo dice, «Borrar el archivo original», «Quitar de Bakin»; ningún valor en la ventana', async () => {
        const bad = [];
        const VAL = 'valor-falso-C83';
        const file = path.join(work, 'cookies-C83.txt');
        fs.writeFileSync(file, `# Netscape HTTP Cookie File\n.youtube.com\tTRUE\t/\tTRUE\t${Math.floor(Date.now() / 1000) + 86400 * 30}\tSID\t${VAL}\n`);
        const imp = await native.engine('cookies_import', { path: file });
        if (!imp?.ok) return `no se importaron: ${JSON.stringify(imp)}`;
        await allClose();
        await native.invoke('btn-settings');
        if (!(await waitFor('set-nav-accounts', 4000))) return `Configuración no abrió: ${JSON.stringify((await native.state()).dialogs)}`;
        await native.invoke('set-nav-accounts');
        await waitFor('cv-status', 3000);
        const t = await native.tree();
        const status = node(t, 'cv-status');
        if (!status || !/cifrad/i.test(`${status.text ?? ''} ${status.label ?? ''}`)) bad.push(`Cuentas no dice que están guardadas: «${status?.text ?? status?.label}»`);
        if (!node(t, 'cv-delete-file') || !node(t, 'cv-forget')) bad.push('sin «Borrar el archivo original» o «Quitar de Bakin»');
        if (JSON.stringify(t).includes(VAL) || JSON.stringify(await native.state()).includes(VAL)) bad.push('el valor de una cookie llegó a la ventana');
        const vault = path.join(dlHome, 'vault');
        const blobs = fs.existsSync(vault) ? fs.readdirSync(vault).filter((f) => f.endsWith('.bin')) : [];
        if (!blobs.length || blobs.some((f) => fs.readFileSync(path.join(vault, f)).includes(VAL))) bad.push('la bóveda no guarda cifrado');
        await native.invoke('cv-delete-file');
        if (!(await until(async () => !fs.existsSync(file), 4000))) bad.push('no borró el archivo original');
        await allClose();
        return bad.join(' · ');
      });
      await check('C129 nativo: la sesión de YouTube desde la extensión (mensajería nativa cifrada, bakin://cookies la toma)', async () => {
        const bad = [];
        const { spawnSync } = await import('node:child_process');
        const VAL = 'valor-falso-C129';
        const text = `# Netscape HTTP Cookie File\n.youtube.com\tTRUE\t/\tTRUE\t${Math.floor(Date.now() / 1000) + 86400 * 30}\tSAPISID\t${VAL}\n.otro-sitio.example\tTRUE\t/\tFALSE\t0\tx\tno-va\n`;
        const body = Buffer.from(JSON.stringify({ cookies: text }));
        const len = Buffer.alloc(4); len.writeUInt32LE(body.length);
        // the browser starts Bakin with the extension's origin and a length-prefixed message
        const { BAKIN_PROBE, ...env } = process.env;
        const host = spawnSync(exe, ['chrome-extension://mekgdfenkaoklmelenfjnjkghahpnbhp/', '--parent-window=0'], { input: Buffer.concat([len, body]), timeout: 30000, env: { ...env, BAKIN_HOME: dlHome, BAKIN_MUTE: '1' } });
        const out = host.stdout || Buffer.alloc(0);
        const reply = out.length > 4 ? JSON.parse(out.subarray(4, 4 + out.readUInt32LE(0)).toString()) : null;
        if (!reply?.ok || reply.count !== 1) return `Bakin no contestó como el navegador espera: ${JSON.stringify(reply)} ${host.error || ''}`;
        const incoming = path.join(dlHome, 'vault', 'cookies-incoming.bin');
        if (!fs.existsSync(incoming)) bad.push('no quedó lo que llegó en la bóveda');
        else if (fs.readFileSync(incoming).includes(VAL)) bad.push('lo que llegó quedó en texto plano');
        // the extension opens bakin://cookies: a second Bakin hands it to this window
        const second = spawn(exe, ['bakin://cookies'], { env: { ...env, BAKIN_HOME: dlHome, BAKIN_MUTE: '1' }, stdio: 'ignore' });
        if (!(await until(async () => second.exitCode !== null, 10000))) { second.kill(); bad.push('la segunda instancia no se fue'); }
        const told = await until(async () => (await toastsNow()).find((x) => /extensión pasó 1 cookie/.test(x)), 5000);
        if (!told) bad.push(`la ventana no tomó las cookies: ${JSON.stringify(await toastsNow())}`);
        if (await until(async () => !fs.existsSync(incoming), 3000) === null) bad.push('lo que llegó no se movió a la bóveda');
        if (JSON.stringify(await native.tree()).includes(VAL) || JSON.stringify(await native.state()).includes(VAL)) bad.push('el valor de una cookie llegó a la ventana');
        if (probe.proc.exitCode !== null) bad.push('Bakin se cerró');
        // «Quitar de Bakin»: the presets that used them turn off
        await allClose();
        await native.invoke('btn-settings');
        if (await waitFor('set-nav-accounts', 4000)) await native.invoke('set-nav-accounts');
        if (await waitFor('cv-forget', 3000)) await native.invoke('cv-forget');
        await allClose();
        return bad.join(' · ');
      });
      await check('nativo: sin pánicos ni errores (Descargas)', noProblems);
      await close();
    }

    // ---- Imágenes, native (PLAN-1.0 α7 P4–P6; QA C450–C461): the real library (BAKIN_LIB=rust) on a
    // download folder of generated pictures and two Wallhaven files, this binary's queue, the Recycle
    // Bin a folder, the copy's two fake monitors (never the real desktop), Wallhaven from fixtures
    const phHome = path.join(work, 'home-photos');
    const phRoot = path.join(work, 'fotos-dl');
    const phMine = path.join(phRoot, 'Fondos');
    const phWh = path.join(phRoot, 'Wallhaven');
    for (const d of [phHome, phMine, phWh]) fs.mkdirSync(d, { recursive: true });
    fs.writeFileSync(path.join(phHome, 'ui-settings.json'), JSON.stringify({ out_dir: phRoot }));
    [[1920, 1080], [1080, 1920], [2560, 1440], [800, 800], [2400, 1000], [1280, 720]].forEach(([w, h], i) => fs.writeFileSync(path.join(phMine, `muestra-${i}.png`), png(w, h, [30 * i, 120, 200 - 20 * i])));
    for (const n of ['wallhaven-fake0.png', 'wallhaven-fake1.png']) fs.copyFileSync(path.join(fx, n), path.join(phWh, n));
    // «Fondos» is a folder the user added; Wallhaven's is Bakin's (its marker, as a download leaves it)
    fs.writeFileSync(path.join(phHome, 'library-folders.json'), JSON.stringify({ folders: [phMine] }));
    fs.writeFileSync(path.join(phWh, '.bakin-media.json'), JSON.stringify({ preset: 'Wallhaven', source: 'wallhaven.cc' }));
    if (fakeYt && fs.existsSync(fakeYt)) {
      const sampleWas = process.env.BAKIN_SAMPLE;
      // the viewer's bars fade after 1.5 s even with animations off (C22)
      Object.assign(process.env, { BAKIN_SAMPLE: '0', BAKIN_FAKE_YTDLP: fakeYt, BAKIN_VIEWER_IDLE_MS: '1500', ...hubEnv });
      await open('photos', []);
      for (const k of ['BAKIN_FAKE_YTDLP', 'BAKIN_VIEWER_IDLE_MS', ...Object.keys(hubEnv)]) delete process.env[k];
      if (sampleWas === undefined) delete process.env.BAKIN_SAMPLE; else process.env.BAKIN_SAMPLE = sampleWas;
    }
    if (probe && probe.name === 'photos') {
      const ph = async () => (await native.state()).published?.photos ?? {};
      const until = async (f, ms = 8000) => { for (let i = 0; i < ms / 100; i++) { const v = await f(); if (v) return v; await sleep(100); } return null; };
      const waitFor = async (id, ms = 6000) => until(async () => node(await native.tree(), id), ms);
      const at = async (name) => (await ph()).names?.indexOf(name) ?? -1;
      const toastAction = async () => (await native.tree()).nodes.find((n) => /^music-toast-\d+-action$/.test(n.id))?.id;
      const phFiles = (d) => fs.readdirSync(d).sort();
      const closeAll = async () => { for (let i = 0; i < 4 && (await native.state()).dialogs.length; i++) { await native.keys('escape'); await sleep(150); } };
      await native.resize(1280, 840);
      await native.invoke('view-photos');
      await check('C450 nativo: Imágenes muestra la grilla 16:9 de la biblioteca real (fotos y fondos), con su tamaño y el visor al tocar', async () => {
        const p = await until(async () => { const x = await ph(); return x.rows === 8 ? x : null; });
        if (!p) return `filas: ${(await ph()).rows}`;
        const bad = [];
        const t = await native.tree();
        for (const id of ['lib-grid', 'ph-0', 'ph-7', 'lib-kind', 'lib-orient', 'lib-minpx', 'lib-color-chip', 'lib-sort', 'btn-select', 'btn-lib-refresh']) if (!node(t, id)) bad.push(`falta ${id}`);
        const b0 = node(t, 'ph-0')?.bounds;
        if (b0 && Math.abs(b0.w * 9 / 16 - b0.h) > 1.5) bad.push(`no es 16:9 (${b0.w}×${b0.h})`);
        if (!(p.cols >= 4)) bad.push(`${p.cols} por fila a 1280`);
        if (!p.names.includes('wallhaven-fake0.png') || !p.names.includes('muestra-3.png')) bad.push(`nombres ${p.names.join(',')}`);
        await native.invoke('ph-2');
        if (!(await until(async () => (await ph()).viewer?.index === 2, 3000))) bad.push('el clic no abrió el visor');
        await native.keys('escape');
        return bad.join(' · ');
      });
      await check('C451 nativo: filtros de Imágenes (Tipo, forma, resolución, color, orden); «Nada coincide» ofrece quitarlos', async () => {
        const bad = [];
        await native.invoke('lib-orient');
        await native.invoke('lib-orient-opt-portrait');
        if ((await until(async () => (await ph()).rows === 1 ? 1 : null, 3000)) !== 1) bad.push(`Verticales: ${(await ph()).rows}`);
        await native.invoke('lib-orient');
        await native.invoke('lib-orient-opt-');
        await native.invoke('lib-minpx');
        await native.invoke('lib-minpx-opt-1440');
        // 2560×1440 only (2400×1000 is shorter than 1440 on its short side)
        if ((await until(async () => (await ph()).rows === 1 ? 1 : null, 3000)) !== 1) bad.push(`1440p o más: ${(await ph()).rows}`);
        await native.invoke('lib-kind-video');
        if (!(await waitFor('lib-empty-clear', 3000))) bad.push('sin «Quitar los filtros»');
        else await native.invoke('lib-empty-clear');
        if ((await until(async () => (await ph()).rows === 8 ? 1 : null, 3000)) !== 1) bad.push(`después de quitar: ${(await ph()).rows}`);
        await native.invoke('lib-color-chip');
        if (!(await waitFor('lib-color-0066cc', 3000))) bad.push('la paleta no abre');
        await native.keys('escape');
        await native.invoke('lib-sort');
        await native.invoke('lib-sort-opt-name');
        const names = (await until(async () => { const x = await ph(); return x.filters?.sort === 'name' ? x.names : null; }, 3000)) ?? [];
        if (names[0] !== 'muestra-0.png') bad.push(`por nombre empieza con ${names[0]}`);
        return bad.join(' · ');
      });
      await check('C452 nativo: elegir varias (tilde, Ctrl+A, Esc), con la barra «n seleccionadas», ♥ a varias', async () => {
        const bad = [];
        await native.invoke('ph-0-tick');
        await native.invoke('ph-1-tick');
        let p = await ph();
        if (!p.selecting || p.selected !== 2) bad.push(`tildes: ${p.selected}`);
        if (!node(await native.tree(), 'selbar')) bad.push('sin la barra');
        await native.keys('ctrl-a');
        if ((await ph()).selected !== 8) bad.push(`Ctrl+A: ${(await ph()).selected}`);
        await native.invoke('sel-fav');
        await sleep(300);
        await native.keys('escape');
        await native.invoke('scope-favorites');
        if (!(await until(async () => (await ph()).rows === 8, 3000))) bad.push(`♥ no llegó a las 8 (Favoritas: ${(await ph()).rows})`);
        await native.invoke('scope-all');
        await until(async () => (await ph()).rows === 8, 3000);
        await native.keys('ctrl-a');
        await native.keys('escape');
        p = await ph();
        if (p.selecting || p.selected) bad.push('Esc no salió de elegir');
        return bad.join(' · ');
      });
      await check('C673 nativo: la grilla de Imágenes como la web: 12 px entre miniaturas, y al elegir varias el título no se mueve (↻ queda)', async () => {
        const bad = [];
        let t = await native.tree();
        const a = node(t, 'ph-0')?.bounds;
        const b = node(t, 'ph-1')?.bounds;
        if (a && b && Math.abs(b.x - (a.x + a.w) - 12) > 1) bad.push(`separación ${b.x - (a.x + a.w)}`);
        const head = node(t, 'btn-lib-refresh')?.bounds;
        await native.invoke('ph-0-tick');
        t = await native.tree();
        const head2 = node(t, 'btn-lib-refresh')?.bounds;
        if (!head2) bad.push('↻ se fue al elegir');
        else if (head && Math.abs(head2.y - head.y) > 1) bad.push(`↻ se movió ${head2.y - head.y}`);
        if (node(t, 'btn-select')) bad.push('☑ sigue al elegir');
        await native.keys('escape');
        return bad.join(' · ');
      });
      await check('C453 nativo: borrar fotos y fondos a la vez: una pregunta, un aviso y un solo «Deshacer» que trae todo', async () => {
        const bad = [];
        const a = await at('muestra-5.png');
        const b = await at('wallhaven-fake1.png');
        await native.invoke(`ph-${a}-tick`);
        await native.invoke(`ph-${b}-tick`);
        await native.keys('delete');
        if (!(await waitFor('dlg-delete-ok', 3000))) return 'no preguntó';
        await native.invoke('dlg-delete-ok');
        await until(async () => (await ph()).rows === 6, 4000);
        if (fs.existsSync(path.join(phMine, 'muestra-5.png')) || fs.existsSync(path.join(phWh, 'wallhaven-fake1.png'))) bad.push('siguen en el disco');
        const have = await native.engine('wh_have');
        if (have.have?.fake1) bad.push('el fondo sigue figurando como «ya la tienes»');
        const undo = await until(toastAction, 3000);
        if (!undo) return [...bad, 'sin «Deshacer»'].join(' · ');
        await native.invoke(undo);
        await until(async () => (await ph()).rows === 8, 4000);
        if (!fs.existsSync(path.join(phMine, 'muestra-5.png')) || !fs.existsSync(path.join(phWh, 'wallhaven-fake1.png'))) bad.push('«Deshacer» no trajo las dos');
        return bad.join(' · ');
      });
      await check('C454 nativo: una foto copiada o borrada desde el Explorador aparece o se va sola (el vigía de la carpeta)', async () => {
        const bad = [];
        fs.copyFileSync(path.join(phMine, 'muestra-0.png'), path.join(phMine, 'copiada-a-mano.png'));
        if (!(await until(async () => (await ph()).names?.includes('copiada-a-mano.png'), 12000))) bad.push('la copiada no apareció');
        fs.unlinkSync(path.join(phMine, 'copiada-a-mano.png'));
        if (!(await until(async () => !(await ph()).names?.includes('copiada-a-mano.png'), 12000))) bad.push('la borrada no se fue');
        return bad.join(' · ');
      });
      await check('C455 nativo: «Poner de fondo» desde el clic derecho: cada monitor de la copia, «Todos», y la marca «Fondo N» (nunca el escritorio real)', async () => {
        const bad = [];
        const i = await at('muestra-1.png');
        await native.mouse(`ph-${i}`, 'right');
        if (!(await waitFor('ph-menu-mon-2', 3000))) return `sin el menú: ${JSON.stringify((await ph()).menu)}`;
        const t = await native.tree();
        for (const id of ['ph-menu-mon-1', 'ph-menu-all', 'ph-menu-frame', 'ph-menu-fav', 'ph-menu-delete']) if (!node(t, id)) bad.push(`falta ${id}`);
        if (node(t, 'ph-menu-redl')) bad.push('«otra medida» en una foto que no es de Wallhaven');
        await native.invoke('ph-menu-mon-2');
        await sleep(400);
        const dry = JSON.parse(fs.readFileSync(path.join(phHome, 'wallpaper-dry.json'), 'utf8'));
        const last = dry[dry.length - 1];
        if (last?.monitor !== 2 || !/muestra-1\.png$/.test(last?.path ?? '')) bad.push(`dry: ${JSON.stringify(last)}`);
        const shown = (await ph()).shown ?? {};
        if (!Object.entries(shown).some(([k, v]) => /muestra-1\.png$/.test(k) && v.join() === '2')) bad.push(`«Fondo 2»: ${JSON.stringify(shown)}`);
        return bad.join(' · ');
      });
      await check('C1014 nativo: «Mostrar en la carpeta» de una imagen (y de un fondo de Wallhaven) abre su carpeta con ella elegida', async () => {
        // a test copy writes what it would open (reveal-dry.jsonl), never starts Explorer
        const dryFile = path.join(phHome, 'reveal-dry.jsonl');
        const bad = [];
        for (const [name, dir] of [['muestra-2.png', phMine], ['wallhaven-fake1.png', phWh]]) {
          const before = fs.existsSync(dryFile) ? fs.readFileSync(dryFile, 'utf8').split('\n').filter(Boolean).length : 0;
          const i = await at(name);
          if (i < 0) { bad.push(`sin ${name}`); continue; }
          await native.mouse(`ph-${i}`, 'right');
          if (!(await waitFor('ph-menu-reveal', 3000))) { bad.push(`${name}: sin «Mostrar en la carpeta»`); continue; }
          await native.invoke('ph-menu-reveal');
          const recs = await until(async () => { const l = fs.existsSync(dryFile) ? fs.readFileSync(dryFile, 'utf8').split('\n').filter(Boolean) : []; return l.length > before ? l : null; }, 3000);
          if (!recs) { bad.push(`${name}: no pidió abrir nada`); continue; }
          const r = JSON.parse(recs.at(-1));
          const want = path.join(dir, name);
          if (r.path.toLowerCase() !== want.toLowerCase()) bad.push(`${name}: abriría ${r.path}`);
          if (r.fallback?.[1] !== `/select,"${r.path}"`) bad.push(`${name}: Explorer recibiría ${JSON.stringify(r.fallback)}`);
        }
        await native.keys('escape');
        return bad.join(' · ');
      });
      await check('C456 nativo: «Ajustar encuadre…»: el recuadro del monitor vertical, flechas, y lo guarda para ese monitor', async () => {
        const bad = [];
        const i = await at('muestra-0.png');
        await native.mouse(`ph-${i}`, 'right');
        if (!(await waitFor('ph-menu-frame', 3000))) return 'sin el menú';
        await native.invoke('ph-menu-frame');
        if (!(await waitFor('dlg-frame', 3000))) return 'no abrió el encuadre';
        await native.invoke('frame-mon-1');
        await native.invoke('frame-box');
        await native.keys('right right right');
        const f = (await ph()).framing;
        if (!(f?.monitor === 1 && f.focus[0] > 0.5)) bad.push(`encuadre ${JSON.stringify(f)}`);
        await native.invoke('frame-ok');
        await sleep(400);
        const wp = JSON.parse(fs.readFileSync(path.join(phHome, 'wallpapers.json'), 'utf8'));
        const key = Object.keys(wp.focus ?? {}).find((k) => /^1080x1920\|.*muestra-0\.png$/.test(k));
        if (!key || !(wp.focus[key][0] > 0.5)) bad.push(`wallpapers.json: ${JSON.stringify(wp.focus)}`);
        if ((await native.state()).dialogs.includes('dlg-frame')) bad.push('no se cerró');
        return bad.join(' · ');
      });
      await check('C672 nativo: «Ajustar encuadre…» empieza en el monitor que más corta y vuelve a abrir donde lo dejaste', async () => {
        const bad = [];
        const i = await at('muestra-0.png');  // 1920×1080, landscape: the vertical monitor cuts it most
        await native.mouse(`ph-${i}`, 'right');
        if (!(await waitFor('ph-menu-frame', 3000))) return 'sin el menú';
        await native.invoke('ph-menu-frame');
        if (!(await waitFor('dlg-frame', 3000))) return 'no abrió';
        let f = (await ph()).framing;
        if (f?.monitor !== 1) bad.push(`empezó en ${f?.monitor}`);
        // C456 left it right of centre on the 1080×1920 one: it opens there
        if (!(f?.focus?.[0] > 0.5)) bad.push(`no volvió donde estaba: ${JSON.stringify(f?.focus)}`);
        await native.invoke('frame-mon-0');
        f = (await ph()).framing;
        if (f?.focus?.[0] !== 0.5) bad.push(`el monitor 1 no está en el centro: ${JSON.stringify(f?.focus)}`);
        await native.invoke('frame-cancel');
        return bad.join(' · ');
      });
      await check('C457 nativo: el visor: ← →, sin flecha en los extremos, I detalles, F favorita, Esc', async () => {
        const bad = [];
        await native.invoke('ph-0');
        if (!(await waitFor('viewer', 3000))) return 'no abrió';
        let t = await native.tree();
        if (node(t, 'viewer-prev')) bad.push('flecha ← en la primera');
        await native.keys('right');
        if ((await ph()).viewer?.index !== 1) bad.push(`→: ${JSON.stringify((await ph()).viewer)}`);
        await native.keys('i');
        t = await native.tree();
        if (!(await ph()).viewer?.details || !node(t, 'viewer-wallpaper') || !node(t, 'viewer-reveal')) bad.push('I no muestra los detalles');
        const fav = node(t, 'viewer-fav')?.label;
        await native.keys('f');
        await sleep(300);
        if (node(await native.tree(), 'viewer-fav')?.label === fav) bad.push('F no cambió la favorita');
        await native.keys('f');
        const n = (await ph()).rows;
        for (let k = 0; k < n; k++) await native.keys('right');
        if (node(await native.tree(), 'viewer-next')) bad.push('flecha → en la última');
        await native.keys('escape');
        if ((await ph()).viewer) bad.push('Esc no cerró');
        return bad.join(' · ');
      });
      await check('C670/C671 nativo: doble clic abre el visor (nunca «seleccionar» vacío); el visor es un panel de 96 % del ancho', async () => {
        const bad = [];
        await native.mouse('ph-1', 'double');
        if (!(await waitFor('viewer', 3000))) return `no abrió: ${JSON.stringify(await ph())}`;
        const p = await ph();
        if (p.selecting) bad.push('quedó en «seleccionar»');
        const t = await native.tree();
        const v = node(t, 'viewer')?.bounds;
        const vw = t.window.viewport.w;
        // the stage: the panel (min(1400, 96vw)) less its 8 px of padding on each side
        if (!v || Math.abs(v.w - (Math.min(1400, Math.floor(vw * 0.96)) - 16)) > 2) bad.push(`ancho ${v?.w} (ventana ${vw})`);
        await native.keys('escape');
        // a double click while selecting also opens it, and the selection stays as it was
        await native.invoke('ph-0-tick');
        await native.mouse('ph-2', 'double');
        await waitFor('viewer', 3000);
        const q = await ph();
        if (!q.viewer || q.selected !== 1) bad.push(`eligiendo: ${JSON.stringify({ viewer: q.viewer, selected: q.selected })}`);
        await native.keys('escape');
        await native.keys('escape');
        return bad.join(' · ');
      });
      await check('C458 nativo: «Volver a bajar en otra medida»: otra medida convive sin preguntar; la misma pregunta una vez', async () => {
        const bad = [];
        const i = await at('wallhaven-fake0.png');
        await native.mouse(`ph-${i}`, 'right');
        if (!(await waitFor('ph-menu-redl', 3000))) return 'sin «Volver a bajar en otra medida…»';
        await native.invoke('ph-menu-redl');
        if (!(await waitFor('dlg-redl', 3000))) return 'no abrió';
        if (!/Original/.test((node(await native.tree(), 'redl-have')?.text ?? node(await native.tree(), 'redl-have')?.label) ?? '')) bad.push('no dice qué medidas tienes');
        await native.invoke('redl-size');
        await native.invoke('redl-size-opt-1920x1080');
        await native.invoke('redl-go');
        if ((await native.state()).dialogs.includes('dlg-redl')) bad.push('otra medida preguntó');
        const got = await until(async () => phFiles(phWh).find((n) => /^wallhaven-fake0-1920x1080\./.test(n)), 15000);
        if (!got) bad.push(`no bajó al lado: ${phFiles(phWh)}`);
        if (!fs.existsSync(path.join(phWh, 'wallhaven-fake0.png'))) bad.push('se perdió el original');
        await until(async () => !(await native.engine('get_state')).queue.total, 15000);
        await native.mouse(`ph-${await at('wallhaven-fake0.png')}`, 'right');
        await waitFor('ph-menu-redl', 3000);
        await native.invoke('ph-menu-redl');
        await waitFor('dlg-redl', 3000);
        await native.invoke('redl-size');
        await native.invoke('redl-size-opt-1920x1080');
        await native.invoke('redl-go');
        if (!(await waitFor('redl-ask', 3000))) bad.push('la misma medida no preguntó');
        else {
          await native.invoke('redl-no');
          if ((await native.state()).dialogs.includes('dlg-redl')) bad.push('«No» no cerró');
        }
        return bad.join(' · ');
      });
      await check('C459 nativo: Wallhaven busca en Rust (la cuenta dice si hay clave, nunca la clave) y el hub sigue funcionando', async () => {
        const bad = [];
        const acc = await native.engine('wallhaven_account');
        if (typeof acc.key !== 'boolean') bad.push(`cuenta: ${JSON.stringify(acc)}`);
        const r = await native.engine('wallhaven_search', { filters: { q: '' }, page: 1 });
        if (!r.ok || !(r.items?.length > 0)) bad.push(`búsqueda: ${JSON.stringify(r).slice(0, 120)}`);
        if (JSON.stringify(r.items?.find((x) => x.id === 'fake0')?.have_sizes) !== '["1920x1080","original"]' && JSON.stringify(r.items?.find((x) => x.id === 'fake0')?.have_sizes) !== '["original","1920x1080"]') bad.push(`marcas ${JSON.stringify(r.items?.find((x) => x.id === 'fake0')?.have_sizes)}`);
        const bad2 = await native.engine('wallhaven_collection', { user: 'no válido!', collection_id: '1' });
        if (bad2.ok !== true && !bad2.error) bad.push('colección inválida sin motivo');
        return bad.join(' · ');
      });
      await check('C460 nativo: «Selección» del hub: tildar filas y cambiar medida y modo de las tildadas o de todas', async () => {
        const bad = [];
        await native.engine('wh_selection', { items: [{ id: 'fake2', width: 2400, height: 1350, file_size: 1000, size: 'original', mode: 'fill' }, { id: 'fake3', width: 1600, height: 900, file_size: 1000, size: 'original', mode: 'fill' }, { id: 'fake4', width: 2400, height: 1350, file_size: 1000, size: 'original', mode: 'fill' }] });
        await native.invoke('btn-download');
        await waitFor('hub-nav', 5000);
        if (!node(await native.tree(), 'wh-go')) await native.invoke('hub-nav-wallhaven');
        if (!(await waitFor('wh-sel-open', 6000))) { await closeAll(); return 'sin «Ver selección»'; }
        await native.invoke('wh-sel-open');
        if (!(await waitFor('whsel-1-tick', 4000))) { await closeAll(); return 'sin las tildes por fila'; }
        await native.invoke('whsel-1-tick');
        await native.invoke('whsel-all-size');
        await native.invoke('whsel-all-size-opt-1920x1080');
        // the change reaches the selection a moment later (more on a busy PC: C460 flaked at 300 ms)
        await until(async () => (await native.engine('wh_selection')).items.map((x) => x.size).join() === 'original,1920x1080,original', 3000);
        let items = (await native.engine('wh_selection')).items;
        if (items.map((x) => x.size).join() !== 'original,1920x1080,original') bad.push(`tildada: ${items.map((x) => x.size)}`);
        await native.invoke('whsel-tick-all');
        await native.invoke('whsel-all-mode');
        await native.invoke('whsel-all-mode-opt-whole');
        await until(async () => (await native.engine('wh_selection')).items.every((x) => x.mode === 'whole'), 3000);
        items = (await native.engine('wh_selection')).items;
        // «Destildar» left none ticked: the mode goes to all of them
        if (items.map((x) => x.mode).join() !== 'whole,whole,whole') bad.push(`«Destildar» y modo para todas: ${items.map((x) => x.mode)}`);
        await native.engine('wh_selection', { items: [] });
        await closeAll();
        return bad.join(' · ');
      });
      await check('C461 nativo: «Eliminadas» de Imágenes: restaurar y quitar de la lista', async () => {
        const bad = [];
        const i = await at('muestra-4.png');
        await native.invoke(`ph-${i}-tick`);
        await native.keys('delete');
        await waitFor('dlg-delete-ok', 3000);
        await native.invoke('dlg-delete-ok');
        await until(async () => !(await ph()).names?.includes('muestra-4.png'), 4000);
        await native.invoke('scope-deleted');
        if (!(await waitFor('ptrash-0-restore', 4000))) return `sin la fila (${JSON.stringify((await ph()).scope)}, ${(await ph()).trash})`;
        await native.invoke('ptrash-0-restore');
        await sleep(400);
        if (!fs.existsSync(path.join(phMine, 'muestra-4.png'))) bad.push('no volvió');
        if (!(await waitFor('lib-empty', 3000))) bad.push('la lista no quedó vacía');
        await native.invoke('scope-all');
        return bad.join(' · ');
      });
      // ---- B3: the web smoke's Imágenes checks with their numbers (QA C21, C22, C44–C46, C57, C58,
      // C140), natively
      const pngSize = (f) => { const b = fs.readFileSync(f); return b.toString('ascii', 1, 4) === 'PNG' ? [b.readUInt32BE(16), b.readUInt32BE(20)] : null; };
      const dryLog = () => { try { return JSON.parse(fs.readFileSync(path.join(phHome, 'wallpaper-dry.json'), 'utf8')); } catch { return []; } };
      await check('C44 nativo: «Poner de fondo…» del visor › «Todos»: cada monitor su copia encuadrada a su forma, en PNG y nunca agrandada', async () => {
        const bad = [];
        const i = await at('muestra-2.png');  // 2560×1440
        await native.invoke(`ph-${i}`);
        if (!(await waitFor('viewer', 3000))) return 'no abrió el visor';
        await native.keys('i');
        if (!(await waitFor('viewer-wallpaper', 3000))) { await closeAll(); return 'el visor no ofrece «Poner de fondo…»'; }
        await native.invoke('viewer-wallpaper');
        if (!(await waitFor('ph-menu-all', 3000))) { await closeAll(); return `sin «Todos los monitores»: ${JSON.stringify((await ph()).menu)}`; }
        const t = await native.tree();
        const mons = t.nodes.filter((n) => /^ph-menu-mon-\d+$/.test(n.id)).map((n) => n.label ?? n.text ?? '');
        // the main monitor first, its size, and the vertical one says so
        if (mons.length !== 2 || !/1920.1080/.test(mons[0]) || !/vertical/i.test(mons[1])) bad.push(`monitores en el menú: ${JSON.stringify(mons)}`);
        const n0 = dryLog().length;
        await native.invoke('ph-menu-all');
        await until(async () => dryLog().length >= n0 + 2, 4000);
        const log = dryLog().slice(n0);
        if (log.map((x) => x.monitor).join() !== '1,2' || log.some((x) => !/muestra-2\.png$/.test(x.path))) bad.push(`«Todos»: ${JSON.stringify(log)}`);
        // 2560×1440 on 1920×1080: the same shape, kept at its own size (never enlarged); on
        // 1080×1920: a vertical cut of it, as tall as the photo
        const sizes = log.map((x) => (x.shown && fs.existsSync(x.shown) ? pngSize(x.shown) : null));
        if (!sizes[0] || sizes[0][0] * 9 !== sizes[0][1] * 16 || sizes[0][0] > 2560) bad.push(`copia del monitor 1: ${JSON.stringify(sizes[0])}`);
        if (!sizes[1] || Math.abs(sizes[1][0] / sizes[1][1] - 1080 / 1920) > 0.01 || sizes[1][1] > 1440) bad.push(`copia del monitor 2: ${JSON.stringify(sizes[1])}`);
        await closeAll();
        return bad.join(' · ');
      });
      await check('C140 nativo: «Poner de fondo» y «Pantalla de bloqueo» solo con una imagen de la biblioteca', async () => {
        const bad = [];
        const n0 = dryLog().length;
        const refused = async (method, p) => { try { const r = await native.engine(method, p); return r?.ok === false || r?.set === false ? '' : JSON.stringify(r); } catch { return ''; } };
        const notImage = path.join(phMine, 'no-es-foto.txt');
        fs.writeFileSync(notImage, 'texto');
        const outside = path.join(work, 'fuera-de-la-biblioteca-C140.png');
        fs.copyFileSync(path.join(phMine, 'muestra-0.png'), outside);
        let r = await refused('wallpaper_set', { path: notImage, number: 1 });
        if (r) bad.push(`aceptó algo que no es una imagen: ${r}`);
        r = await refused('wallpaper_set', { path: outside, number: 1 });
        if (r) bad.push(`puso de fondo una imagen de fuera de la biblioteca: ${r}`);
        r = await refused('lockscreen_set', { path: outside });
        if (r) bad.push(`pantalla de bloqueo con una imagen de afuera: ${r}`);
        fs.rmSync(notImage, { force: true });
        fs.rmSync(outside, { force: true });
        if (dryLog().length !== n0) bad.push('el registro simulado cambió');
        return bad.join(' · ');
      });
      await check('C46 nativo: cada foto con su color dominante (en segundo plano) y su tamaño real en el visor', async () => {
        const bad = [];
        // the colours are worked out in the background; the index keeps them in its cache
        // (written on the next read of the library: ↻), one of Wallhaven's 29 for each photo
        const pal = [...fs.readFileSync(new URL('../desktop/gui/src/bakin/sample.rs', import.meta.url), 'utf8').split('pub const PALETTE')[1].split('];')[0].matchAll(/0x([0-9a-f]{6})/g)].map((m) => m[1]);
        const colours = () => { try { return Object.values(JSON.parse(fs.readFileSync(path.join(phHome, 'cache', 'library-index.json'), 'utf8')).facts ?? {}).map((f) => f.c).filter(Boolean); } catch { return []; } };
        const got = await until(async () => { await native.invoke('btn-lib-refresh'); await sleep(500); const c = colours(); return c.length >= 8 ? c : null; }, 15000);
        if (!got) {
          let facts = {}; try { facts = JSON.parse(fs.readFileSync(path.join(phHome, 'cache', 'library-index.json'), 'utf8')).facts ?? {}; } catch { /* none */ }
          bad.push(`colores: ${colours().length} de 8 fotos; sin color: ${Object.entries(facts).filter(([, f]) => f.w && !f.c).map(([k]) => path.basename(k.split('|')[0])).join(', ')}`);
        }
        else if (got.some((c) => !pal.includes(c))) bad.push(`colores fuera de los 29: ${got.filter((c) => !pal.includes(c))}`);
        const i = await at('muestra-4.png');  // 2400×1000
        await native.invoke(`ph-${i}`);
        await waitFor('viewer', 3000);
        await native.keys('i');
        const meta = node(await native.tree(), 'viewer-meta');
        if (!/2400×1000/.test(meta?.label ?? '')) bad.push(`el visor no dice 2400×1000: «${meta?.label}»`);
        await closeAll();
        return bad.join(' · ');
      });
      await check('C57 nativo: el color se quita tocándolo otra vez o con la × del chip (sin abrir la paleta)', async () => {
        const bad = [];
        const color = async () => (await ph()).filters?.color ?? '';
        await closeAll();
        const dot = async () => {
          if (!node(await native.tree(), 'lib-color-0066cc')) await native.invoke('lib-color-chip');
          if (!(await waitFor('lib-color-0066cc', 3000))) return false;
          await native.invoke('lib-color-0066cc');
          return true;
        };
        if (!(await dot())) return `la paleta no abre: ${JSON.stringify((await native.state()).dialogs)}`;
        if ((await until(async () => (await color()) === '0066cc', 3000)) === null) bad.push(`elegir: «${await color()}»`);
        if (!node(await native.tree(), 'lib-color-clear')) bad.push('con un color no aparece la ×');
        await dot();  // the same colour again
        if ((await until(async () => (await color()) === '', 3000)) === null) bad.push(`el mismo color otra vez no lo quitó: «${await color()}»`);
        await dot();
        await until(async () => (await color()) === '0066cc', 3000);
        await native.keys('escape');
        if (node(await native.tree(), 'lib-color-palette')) await native.keys('escape');
        await native.invoke('lib-color-clear');
        if ((await until(async () => (await color()) === '', 3000)) === null) bad.push(`la × no lo quitó: «${await color()}»`);
        if (node(await native.tree(), 'lib-color-palette')) bad.push('la × abrió la paleta');
        if (node(await native.tree(), 'lib-color-clear')) bad.push('la × sigue sin color elegido');
        await until(async () => (await ph()).rows === 8, 3000);
        return bad.join(' · ');
      });
      await check('C58 nativo: «Seleccionar» es el botón redondo; eligiendo, la barra toma el lugar de los filtros y ⋯ tiene el resto', async () => {
        const bad = [];
        let t = await native.tree();
        const b = node(t, 'btn-select')?.bounds;
        if (!b || Math.abs(b.w - b.h) > 1 || b.w > 48) bad.push(`«Seleccionar» mide ${b ? `${b.w}×${b.h}` : 'nada'}`);
        await native.invoke('btn-select');
        t = await native.tree();
        if (!node(t, 'selbar')) bad.push('sin la barra');
        const left = ['lib-orient', 'lib-minpx', 'lib-color-chip', 'lib-sort', 'lib-kind'].filter((id) => node(t, id));
        if (left.length) bad.push(`los filtros siguen: ${left.join(', ')}`);
        const shown = t.nodes.filter((n) => /^sel-[a-z]+$/.test(n.id) && n.visible && n.interactive).length;
        if (shown > 6) bad.push(`${shown} acciones a la vista`);
        await native.invoke('sel-more');
        if (!(await waitFor('sel-menu', 2000))) bad.push('⋯ no abre las demás acciones');
        await native.keys('escape');
        if (node(await native.tree(), 'sel-menu')) await native.keys('escape');
        if (!node(await native.tree(), 'sel-done')) await native.invoke('btn-select');
        await native.invoke('sel-done');
        t = await native.tree();
        if (!node(t, 'lib-orient') || node(t, 'selbar')) bad.push('al terminar no vuelven los filtros');
        return bad.join(' · ');
      });
      await check('C22 nativo: el visor, ← → sin salto (una caja dentro de la ventana), detalles cerrados al abrir, los controles se esconden solos', async () => {
        const bad = [];
        const a = await at('muestra-0.png');  // 1920×1080
        const v = await at('muestra-1.png');  // 1080×1920
        await native.invoke(`ph-${a}`);
        if (!(await waitFor('viewer', 3000))) return 'no abrió';
        if ((await ph()).viewer?.details) bad.push('los detalles abren abiertos');
        const box = async () => node(await native.tree(), 'viewer')?.bounds;
        const b0 = await box();
        for (let k = 0; k < Math.abs(v - a); k++) await native.keys(v > a ? 'right' : 'left');
        const b1 = await box();
        const vp = (await native.tree()).window.viewport;
        if (!b0 || !b1 || ['x', 'y', 'w', 'h'].some((k) => Math.abs(b0[k] - b1[k]) > 0.5)) bad.push(`la caja saltó: ${JSON.stringify(b0)} → ${JSON.stringify(b1)}`);
        if (b1 && (b1.x < 0 || b1.y < 0 || b1.x + b1.w > vp.w + 0.5 || b1.y + b1.h > vp.h + 0.5)) bad.push(`la caja sale de la ventana: ${JSON.stringify(b1)} en ${JSON.stringify(vp)}`);
        // BAKIN_VIEWER_IDLE_MS=1500 in this copy: the bars fade, the pointer brings them back
        await native.mouse('viewer', 'move');
        const idle = await until(async () => (await ph()).viewer?.idle, 4000);
        if (!idle) bad.push('los controles no se esconden solos');
        // the pointer somewhere else over the viewer
        const vb = (await box()) ?? { x: 100, y: 100, w: 200, h: 200 };
        await native.mouse({ x: vb.x + vb.w / 2 + 37, y: vb.y + vb.h / 2 + 23 }, 'move');
        if (!(await until(async () => (await ph()).viewer?.idle === false, 2000))) bad.push('mover el mouse no los trae');
        await closeAll();
        return bad.join(' · ');
      });
      await check('C21 nativo: bajar y subir por las fotos no vuelve a decodificar ni a mostrar nada de cero', async () => {
        const bad = [];
        await native.resize(720, 420);
        await sleep(400);
        const thumbs = async () => (await native.state()).published?.thumbs ?? {};
        const first = await until(async () => { const t = await native.tree(); return node(t, 'ph-0')?.visible ? t : null; }, 3000);
        if (!first) return 'sin la primera foto';
        await sleep(800);  // every visible thumbnail in
        const before = await thumbs();
        const reads = (await ph()).reads;
        for (let i = 0; i < 12; i++) await native.mouse('lib-grid', 'wheel', -240);
        const low = await native.tree();
        if (node(low, 'ph-0')?.visible) bad.push('la grilla no bajó');
        await sleep(800);  // the ones further down come in once
        const down = await thumbs();
        for (let i = 0; i < 12; i++) await native.mouse('lib-grid', 'wheel', 240);
        await sleep(800);
        if (!node(await native.tree(), 'ph-0')?.visible) bad.push('no volvió arriba');
        // the 8 thumbnails fit the cache: back up, none is decoded again (it would flash in)
        const up = await thumbs();
        if (before.decoded === undefined) bad.push('la sonda no publica la caché de miniaturas');
        else if (up.decoded !== down.decoded || (up.evicted ?? 0) > (before.evicted ?? 0)) bad.push(`se volvieron a decodificar: ${JSON.stringify(before)} → ${JSON.stringify(down)} → ${JSON.stringify(up)}`);
        if ((await ph()).reads !== reads) bad.push('la lista se volvió a leer');
        await native.resize(1280, 840);
        return bad.join(' · ');
      });
      await check('C182 nativo: cada parada de Tab muestra el anillo de foco (Imágenes)', ringProblems);
      await check('C177 nativo: sin texto cortado a 1280/980/720 (Imágenes)', () => widthsProblems());
      await check('C176 nativo: nunca tuvo el primer plano (Imágenes)', neverForeground);
      await check('nativo: sin pánicos ni errores (Imágenes)', noProblems);
      await close();
    }

    // ---- The review of 2026-12-07 on the user's library, on generated data (QA C911–C920): the
    // real library (BAKIN_SAMPLE=0) with half-downloaded files, a soundtrack, an album with guests,
    // an «Artist - Title» upload under a channel's name, 12 pairs of duplicates and a music folder
    // with its sidecars. The songs are 4 KB of zeros; their tags come from the engine's cache
    // (library/audio-tags.json, which the index reads: R41). The Recycle Bin is a folder.
    const rvHome = path.join(work, 'home-review');
    const rvRoot = path.join(work, 'review-dl');
    const rvMusic = path.join(rvRoot, 'Música');
    const rvMine = path.join(work, 'review-mis-cosas');
    const rvBin = path.join(work, 'review-bin');
    // C970: a folder of pictures the user added to Imágenes (the music ones never show there)
    const rvFotos = path.join(work, 'review-fotos');
    for (const d of [path.join(rvHome, 'library'), rvMusic, rvMine, rvBin, path.join(rvFotos, 'viaje'), path.join(rvMusic, 'Queen', 'Cover')]) fs.mkdirSync(d, { recursive: true });
    fs.writeFileSync(path.join(rvHome, 'ui-settings.json'), JSON.stringify({ out_dir: rvRoot, musicbrainz: false, lyrics_online: false }));
    fs.writeFileSync(path.join(rvHome, 'library-folders.json'), JSON.stringify({ folders: [rvMine, rvFotos], photo_folders: [rvFotos.toLowerCase()] }));
    fs.writeFileSync(path.join(rvMusic, '.bakin-media.json'), '{"preset": "Música"}');
    const rvTags = {};
    const song = (dir, name, tags, bytes = 4096) => {
      const p = path.join(dir, name);
      fs.writeFileSync(p, Buffer.alloc(bytes));
      const st = fs.statSync(p);
      rvTags[`${p}|${st.size}|${Math.floor(st.mtimeMs / 1000)}`] = { title: '', artist: '', album: '', duration: 200, bitrate: 160, codec: 'opus', lossless: false, yt_id: null, ...tags };
    };
    song(rvMusic, 'Boyeboy - Love.m4a', { title: 'Love', artist: 'Boyeboy', codec: 'aac', bitrate: 128 });
    fs.writeFileSync(path.join(rvMusic, 'Boyeboy - Love.opus'), '');            // 0 bytes (C911)
    fs.writeFileSync(path.join(rvMusic, 'Boyeboy - Love.temp.m4a'), 'x');       // yt-dlp stopped converting
    const wire = '...and all the pieces matter';
    ['Tom Waits', 'Steve Earle', 'Paul Weller', 'Pablo'].forEach((a, i) => song(rvMusic, `wire-${i}.opus`, { title: `Wire ${i}`, artist: a, album: i === 1 ? '… and all the pieces matter' : wire }));
    ['Kanye West', 'Kanye West, Kid Cudi', 'Kanye West feat. Mr Hudson'].forEach((a, i) => song(rvMusic, `808-${i}.opus`, { title: `Heartbreak ${i}`, artist: a, album: '808s & Heartbreak' }));
    song(rvMusic, 'tiesto.opus', { title: 'DJ Tiesto - Welcome To Ibiza', artist: 'UZUMAKI NARUTO CSGO' });
    // C1027: YouTube Music's credits with a name said three times
    song(rvMusic, 'atlus.opus', { title: 'Tema repetido', artist: 'ATLUS Sound Team, ATLUS GAME MUSIC, ATLUS Sound Team, atlus sound team', album: 'Shin Megami Tensei V' });
    ['(Hi-DRIVERS)', '*namirin', '-Prey', '… And Justice'].forEach((a, i) => song(rvMusic, `sym-${i}.opus`, { title: `Símbolo ${i}`, artist: a }));  // C927
    // C921: three artists' «Greatest Hits», each in its own folder, and a «Various Artists» compilation in two
    ['Queen', 'ABBA', 'Eagles'].forEach((a, i) => { const d = path.join(rvMusic, a); fs.mkdirSync(d, { recursive: true }); song(d, `gh-${i}.opus`, { title: `Hit ${i}`, artist: a, album: 'Greatest Hits' }); });
    ['Uno', 'Dos'].forEach((a, i) => { const d = path.join(rvMusic, `va-${i}`); fs.mkdirSync(d, { recursive: true }); song(d, `va-${i}.opus`, { title: `Compilado ${i}`, artist: a, album: 'Éxitos 2026', album_artist: 'Various Artists' }); });
    for (let i = 0; i < 12; i++) {
      song(rvMusic, `Doble ${i}.opus`, { title: `Doble ${i}`, artist: 'Gemelos', bitrate: 160 });
      song(rvMine, `Doble ${i} (copia).opus`, { title: `Doble ${i}`, artist: 'Gemelos', bitrate: i % 2 ? 160 : 96 });
    }
    song(rvMine, 'Pista.opus', { title: 'Pista', artist: 'Alguien' });
    fs.writeFileSync(path.join(rvMine, 'Pista.webp'), png(30, 30, [10, 10, 10]));   // its thumbnail (C920)
    fs.writeFileSync(path.join(rvMine, 'cover.png'), png(300, 300, [20, 20, 20]));  // album art
    fs.writeFileSync(path.join(rvMine, 'Pista.lrc'), '[00:01.00]hola');
    fs.writeFileSync(path.join(rvMine, 'Atajo.lnk'), 'lnk');
    fs.writeFileSync(path.join(rvMine, 'playa.png'), png(64, 48, [0, 102, 204]));   // saved among the songs
    // the user's case (C970): an album's Cover subfolder with a 3000×3000 picture, in the music folder
    fs.writeFileSync(path.join(rvMusic, 'Queen', 'Cover', 'Front 3000.jpg'), png(3000, 3000, [200, 30, 30]));
    fs.writeFileSync(path.join(rvFotos, 'yo.png'), png(64, 48, [10, 160, 90]));
    fs.writeFileSync(path.join(rvFotos, 'viaje', 'cerro.png'), png(48, 64, [90, 60, 30]));
    fs.writeFileSync(path.join(rvHome, 'library', 'audio-tags.json'), JSON.stringify({ v: 1, items: rvTags }));
    const rvSongs = Object.keys(rvTags).length;
    await open('review', [], { BAKIN_SAMPLE: '0', BAKIN_FAKE_BIN: rvBin });
    if (probe && probe.name === 'review') {
      const mus = async () => (await native.state()).published?.music ?? {};
      const until = async (f, ms = 8000) => { for (let i = 0; i < ms / 100; i++) { const v = await f(); if (v) return v; await sleep(100); } return null; };
      const closeAll = async () => { for (let i = 0; i < 4 && (await native.state()).dialogs.length; i++) { await native.keys('escape'); await sleep(150); } };
      await native.resize(1280, 820);
      await native.invoke('mv-songs');
      await check('C911 nativo: los archivos a medio bajar (0 bytes, .temp.*) no son temas', async () => {
        const m = await until(async () => { const x = await mus(); return x.rows === rvSongs ? x : null; });
        if (!m) return `Todo tiene ${(await mus()).rows} (esperaba ${rvSongs})`;
        const bad = [];
        const loves = m.titles.filter((x) => x[0].includes('Love'));
        if (loves.length !== 1) bad.push(`«Love» ${loves.length} veces`);
        const empty = m.titles.filter((x) => !x[2]);
        if (empty.length) bad.push(`${empty.length} con 0:00`);
        if (!/^\d+ temas$/.test(await text('lib-count')) || !(await text('lib-count')).startsWith(`${rvSongs} `)) bad.push(`el título dice «${await text('lib-count')}»`);
        return bad.join(' · ');
      });
      await check('C915 nativo: el artista de «Artista - Tema» y no el canal que lo subió', async () => {
        const m = await mus();
        const t = m.titles.find((x) => x[0] === 'Welcome To Ibiza');
        if (!t) return `sin «Welcome To Ibiza»: ${JSON.stringify(m.titles.filter((x) => /Ibiza/.test(x[0])))}`;
        if (t[1] !== 'DJ Tiesto') return `artista «${t[1]}»`;
        await native.invoke('mv-artists');
        const g = await until(async () => { const x = await mus(); return x.kind === 'Groups' ? x : null; });
        if (g.group_list.some((x) => /UZUMAKI/.test(x[0]))) return 'el canal sigue en Artistas';
        return '';
      });
      await check('C914/C919 nativo: un recopilatorio es un álbum («Varios artistas»), los invitados no parten el del artista, y el título cuenta lo mismo que la barra', async () => {
        const bad = [];
        const artists = await mus();
        const named = (l) => l.filter((x) => x[0]).length;
        if (!(await text('lib-count')).startsWith(`${named(artists.group_list)} `)) bad.push(`Artistas: «${await text('lib-count')}» con ${named(artists.group_list)} tarjetas con nombre`);
        await native.invoke('mv-albums');
        const m = await until(async () => { const x = await mus(); return x.kind === 'Groups' && x.group_list.some((g) => g[0] === wire || g[0].includes('pieces')) ? x : null; });
        if (!m) return `sin el recopilatorio: ${JSON.stringify((await mus()).group_list)}`;
        const wires = m.group_list.filter((g) => /pieces matter/.test(g[0]));
        if (wires.length !== 1 || !wires[0][2] || wires[0][3] !== 4) bad.push(`The Wire: ${JSON.stringify(wires)}`);
        const k = m.group_list.filter((g) => /808s/.test(g[0]));
        if (k.length !== 1 || k[0][1] !== 'Kanye West' || k[0][3] !== 3) bad.push(`808s: ${JSON.stringify(k)}`);
        if (!(await text('lib-count')).startsWith(`${named(m.group_list)} `)) bad.push(`Álbumes: «${await text('lib-count')}» con ${named(m.group_list)} tarjetas con nombre`);
        await native.invoke(`group-${m.group_list.indexOf(wires[0])}`);
        if (!(await until(async () => ((await mus()).rows === 4 ? 1 : null), 3000))) bad.push(`la tarjeta abre ${(await mus()).rows} temas`);
        // C921: same name, other folders, other artists: three cards; a «Various Artists» tag joins folders
        await native.invoke('mv-albums');
        const m2 = await until(async () => { const x = await mus(); return x.kind === 'Groups' && x.group_list.some((g) => g[0] === 'Greatest Hits') ? x : null; });
        const gh = (m2?.group_list ?? []).filter((g) => g[0] === 'Greatest Hits');
        if (gh.length !== 3 || gh.some((g) => g[2] || g[3] !== 1) || gh.map((g) => g[1]).sort().join() !== 'ABBA,Eagles,Queen') bad.push(`Greatest Hits: ${JSON.stringify(gh)}`);
        const va = (m2?.group_list ?? []).filter((g) => g[0] === 'Éxitos 2026');
        if (va.length !== 1 || !va[0][2] || va[0][3] !== 2) bad.push(`Éxitos 2026: ${JSON.stringify(va)}`);
        const queen = gh.find((g) => g[1] === 'Queen');
        if (queen) {
          await native.invoke(`group-${m2.group_list.indexOf(queen)}`);
          if (!(await until(async () => ((await mus()).rows === 1 ? 1 : null), 3000))) bad.push(`Greatest Hits de Queen abre ${(await mus()).rows} temas`);
        }
        await native.invoke('mv-songs');
        return bad.join(' · ');
      });
      await check('C927 nativo: Artistas y Álbumes ordenan por la letra, no por el símbolo de adelante', async () => {
        await native.invoke('mv-artists');
        const g = await until(async () => { const x = await mus(); return x.kind === 'Groups' && x.group_list.some((a) => a[0] === '*namirin') ? x : null; });
        if (!g) return `sin «*namirin» en Artistas: ${JSON.stringify((await mus()).group_list?.slice(0, 5))}`;
        const names = g.group_list.map((a) => a[0]).filter(Boolean);
        const key = (n) => n.toLowerCase().replace(/^[^\p{L}\p{N}]+/u, '') || n.toLowerCase();
        const off = names.findIndex((n, i) => i && key(names[i - 1]) > key(n));
        await native.invoke('mv-songs');
        if (/^[^\p{L}\p{N}]/u.test(names[0])) return `empieza con «${names[0]}»`;
        if (off > 0) return `«${names[off - 1]}» antes de «${names[off]}»: ${names.join(', ')}`;
        return '';
      });
      await check('C1027 nativo: un artista acreditado varias veces se ve una sola vez (la lista y Artistas; el reproductor toma ese mismo dato)', async () => {
        await closeAll();
        await native.invoke('mv-songs');
        const m = await until(async () => { const x = await mus(); return x.titles?.some((t) => t[0] === 'Tema repetido') ? x : null; });
        if (!m) return 'sin «Tema repetido»';
        const bad = [];
        const t = m.titles.find((x) => x[0] === 'Tema repetido');
        if (t[1] !== 'ATLUS Sound Team, ATLUS GAME MUSIC') bad.push(`la lista dice «${t[1]}»`);
        // (the player bar, the mini and Windows' media panel take the song's artist from this same
        // list: the index drops the repeats once, for all of them)
        await native.invoke('mv-artists');
        const g = await until(async () => { const x = await mus(); return x.kind === 'Groups' ? x : null; });
        const atlus = (g?.group_list ?? []).filter((x) => /atlus/i.test(x[0]));
        if (atlus.length !== 1 || atlus[0][0] !== 'ATLUS Sound Team, ATLUS GAME MUSIC') bad.push(`Artistas: ${JSON.stringify(atlus)}`);
        await native.invoke('mv-songs');
        return bad.join(' · ');
      });
      await check('C912 nativo: Duplicados dice qué copia es cuál, muestra todos los grupos y cuál queda', async () => {
        await closeAll();
        await native.invoke('mv-songs');
        await native.invoke('mus-more');
        await native.invoke('mus-dupes');
        if (!(await until(async () => ((await mus()).dialog === 'dlg-dupes' ? 1 : null), 3000))) return 'no abrió';
        const t = await native.tree();
        const bad = [];
        const heads = t.nodes.filter((n) => /^dlg-dupes-g\d+$/.test(n.id));
        if (heads.length !== 12) bad.push(`${heads.length} grupos en la lista (12)`);
        if (!/^1 de 12 · /.test(node(t, 'dlg-dupes-g0')?.text ?? '')) bad.push(`encabezado «${node(t, 'dlg-dupes-g0')?.text}»`);
        for (let g = 0; g < 12; g++) {
          const names = [0, 1].map((i) => node(t, `dlg-dupes-${g}-${i}-name`)?.text ?? '');
          const infos = [0, 1].map((i) => node(t, `dlg-dupes-${g}-${i}-info`)?.text ?? '');
          if (names[0] === names[1]) { bad.push(`grupo ${g}: las dos copias se llaman igual («${names[0]}»)`); continue; }
          if (!infos.every((x) => /\d:\d\d/.test(x) && /kbps/.test(x) && /(KB|MB)/.test(x) && /agregado el/.test(x))) bad.push(`grupo ${g}: falta duración, calidad, tamaño o fecha («${infos[0]}»)`);
          const keep = [0, 1].find((i) => node(t, `dlg-dupes-${g}-${i}`)?.toggled === true || node(t, `dlg-dupes-${g}-${i}`)?.checked === true);
          const stays = infos.findIndex((x) => x.startsWith('Queda'));
          if (stays < 0 || infos.filter((x) => x.startsWith('Queda')).length !== 1) { bad.push(`grupo ${g}: no dice cuál queda`); continue; }
          if (keep !== undefined && keep !== stays) bad.push(`grupo ${g}: «Queda» no es la marcada`);
          // the best quality stays; between equals, the one in Bakin's folder (Música), not the copy
          if (/\(copia\)/.test(names[stays])) bad.push(`grupo ${g}: queda la copia de «Mis cosas»`);
        }
        if (!(await native.tree()).nodes.some((n) => n.id === 'dlg-dupes-apply')) bad.push('sin «Dejar uno de cada grupo»');
        await closeAll();
        return bad.slice(0, 6).join(' · ');
      });
      await check('C913 nativo: «Limpiar títulos y artistas» muestra «antes → después» entero', async () => {
        await closeAll();
        await native.invoke('mv-songs');
        await native.invoke('mus-more');
        await native.invoke('mus-clean');
        if (!(await until(async () => ((await mus()).dialog === 'dlg-clean' ? 1 : null), 3000))) return 'no abrió';
        const t = await native.tree();
        const afters = t.nodes.filter((n) => /^dlg-clean-\d+-after$/.test(n.id));
        const bad = [];
        if (!afters.length) bad.push('sin filas «después»');
        const cut = afters.filter((n) => n.visible && n.clipped).map((n) => n.id);
        if (cut.length) bad.push(`cortadas: ${cut.slice(0, 3).join(', ')}`);
        const tiesto = afters.find((n) => /Welcome To Ibiza/.test(n.text ?? ''));
        if (!tiesto || !/DJ Tiesto/.test(tiesto.text)) bad.push('no propone el artista del título (sobre las etiquetas del archivo)');
        const before = tiesto && node(t, tiesto.id.replace('-after', '-before'));
        if (before && !/UZUMAKI/.test(before.text ?? '')) bad.push(`«antes» dice «${before.text}»`);
        await closeAll();
        return bad.join(' · ');
      });
      await check('C920/C970 nativo: Imágenes no mira las carpetas de música (ni la tapa de 3000 px en Cover, ni .lnk/.lrc); la carpeta de fotos sí, y «Todo» cuenta lo que lista', async () => {
        const ph = async () => (await native.state()).published?.photos ?? {};
        await native.invoke('view-photos');
        const p = await until(async () => { const x = await ph(); return x.names?.includes('yo.png') && x.names?.includes('cerro.png') ? x : null; });
        const t = await native.tree();
        await native.invoke('view-music');
        if (!p) return `sin las fotos de la carpeta de Imágenes: ${JSON.stringify((await ph()).names)}`;
        const bad = [];
        const leaked = p.names.filter((n) => /\.(lnk|lrc)$|^cover\.png$|^Pista\.webp$|^playa\.png$|^Front 3000\.jpg$/.test(n));
        if (leaked.length) bad.push(`se coló ${leaked.join(', ')}`);
        if (p.names.length !== 2) bad.push(`Imágenes muestra ${p.names.join(', ')}`);
        // «Todo» in Imágenes' sidebar counts what it lists (C971)
        if (p.all !== p.rows) bad.push(`«Todo» cuenta ${p.all} y lista ${p.rows}`);
        // Imágenes' Carpetas: the pictures' folder, never the music ones
        const cols = t.nodes.filter((n) => /^col-[^-]/.test(n.id) && !/-remove$/.test(n.id)).map((n) => n.label || n.text || n.id);
        if (!cols.some((c) => c.includes('review-fotos'))) bad.push(`sin la carpeta de fotos en Carpetas (${cols.join(', ')})`);
        if (cols.some((c) => /Música|review-mis-cosas/.test(c))) bad.push(`una carpeta de música en las de Imágenes (${cols.join(', ')})`);
        return bad.join(' · ');
      });
      await check('C1010 nativo: el reproductor real de la ventana principal hace los controles multimedia de Windows, salvo en una copia de prueba (sus teclas son del usuario)', async () => {
        // the window's player used to have none at all (only `bakin --mini` made them): the real
        // session is checked by hand (QA C1010 M); here, that this copy is the real player and
        // that it left Windows' media keys alone
        const k = (await native.state()).published?.media_keys;
        if (k?.player !== 'real') return `no es el reproductor real: ${JSON.stringify(k)}`;
        if (k.wanted !== false || k.on !== false) return `una copia de prueba tomó las teclas multimedia: ${JSON.stringify(k)}`;
        return '';
      });
      await check('C1014 nativo: «Mostrar en la carpeta» de un tema abre su carpeta con el tema elegido (/select,"ruta" entera, con espacios y paréntesis)', async () => {
        // the user: «abre el Explorador pero no la carpeta del archivo». A test copy never opens
        // Explorer: it writes what it would have opened (reveal-dry.jsonl)
        await closeAll();
        await native.invoke('mv-songs');
        await until(async () => ((await mus()).rows === rvSongs ? 1 : null));
        const dryFile = path.join(rvHome, 'reveal-dry.jsonl');
        const before = fs.existsSync(dryFile) ? fs.readFileSync(dryFile, 'utf8').split('\n').filter(Boolean).length : 0;
        // a real library's rows are `row-<item id>` (the menu's own pieces aside)
        const rows = (await native.tree()).nodes.filter((n) => /^row-/.test(n.id) && !/-(tick|fav|upgrade|menu)$/.test(n.id) && !/^row-(reveal|delete)$/.test(n.id));
        const row = rows.find((n) => /Doble \d/.test(`${n.label ?? ''} ${n.text ?? ''}`)) ?? rows[0];
        if (!row) return 'sin filas';
        await native.mouse(row.id, 'right');
        if (!(await until(async () => node(await native.tree(), 'row-reveal'), 3000))) return 'sin «Mostrar en la carpeta» en el menú';
        await native.invoke('row-reveal');
        const recs = await until(async () => { const l = fs.existsSync(dryFile) ? fs.readFileSync(dryFile, 'utf8').split('\n').filter(Boolean) : []; return l.length > before ? l : null; }, 3000);
        if (!recs) return 'no pidió abrir nada';
        const r = JSON.parse(recs.at(-1));
        const bad = [];
        if (!fs.existsSync(r.path) || !fs.statSync(r.path).isFile()) bad.push(`no es un archivo: ${r.path}`);
        if (!r.path.startsWith(rvMusic) && !r.path.startsWith(rvMine)) bad.push(`fuera de la biblioteca: ${r.path}`);
        if (r.how !== 'SHOpenFolderAndSelectItems') bad.push(`cómo: ${r.how}`);
        if (r.fallback?.[0] !== 'explorer.exe' || r.fallback?.[1] !== `/select,"${r.path}"`) bad.push(`Explorer recibiría ${JSON.stringify(r.fallback)}`);
        if (/Doble/.test(row.label ?? row.text ?? '') && !/ /.test(path.basename(r.path))) bad.push(`el nombre sin espacios: ${r.path}`);
        const toast = ((await mus()).toasts ?? []).find((x) => /no está/.test(x));
        if (toast) bad.push(`avisó «${toast}»`);
        return bad.join(' · ');
      });
      await check('C916/C917 nativo: Eliminadas dice cuántas hay y dibuja solo las filas a la vista', async () => {
        await closeAll();
        await native.invoke('mv-songs');
        await until(async () => ((await mus()).rows === rvSongs ? 1 : null));
        await native.keys('ctrl-a');
        await native.keys('delete');
        if (!(await until(async () => node(await native.tree(), 'dlg-delete-ok'), 3000))) return 'no preguntó';
        await native.invoke('dlg-delete-ok');
        await native.invoke('mv-deleted');
        const m = await until(async () => { const x = await mus(); return x.trash?.length === rvSongs ? x : null; });
        if (!m) return `Eliminadas tiene ${(await mus()).trash?.length} (esperaba ${rvSongs})`;
        const bad = [];
        if (await text('lib-count') !== `${rvSongs} archivos`) bad.push(`el título dice «${await text('lib-count')}»`);
        const rows = (await native.tree()).nodes.filter((n) => /^trash-\d+$/.test(n.id)).length;
        if (!(rows > 0 && rows < rvSongs)) bad.push(`${rows} filas armadas de ${rvSongs} (sin virtualizar)`);
        return bad.join(' · ');
      });
      // the fake Recycle Bin's files ($R data, $I with the original path) — never the real bin
      const binFiles = (prefix) => fs.readdirSync(rvBin, { withFileTypes: true }).filter((d) => d.isDirectory())
        .flatMap((d) => fs.readdirSync(path.join(rvBin, d.name)).filter((f) => f.startsWith(prefix)).map((f) => path.join(rvBin, d.name, f)));
      const originalOf = (iFile) => { const b = fs.readFileSync(iFile); const n = b.readInt32LE(24); return b.subarray(28, 28 + 2 * n).toString('utf16le').replace(/\0.*$/, ''); };
      const reopenTrash = async () => { await native.invoke('mv-songs'); await native.invoke('mv-deleted'); };
      await check('C1023 nativo: Eliminadas sigue a la Papelera: lo vaciado o restaurado desde Windows se va solo (y el restaurado vuelve a Todo)', async () => {
        await closeAll();
        if (!fs.existsSync(rvBin) || !binFiles('$R').length) {
          // alone (-Only): everything to the bin first, as C916 does
          await native.invoke('mv-songs');
          await until(async () => ((await mus()).rows === rvSongs ? 1 : null));
          await native.keys('ctrl-a');
          await native.keys('delete');
          if (await until(async () => node(await native.tree(), 'dlg-delete-ok'), 3000)) await native.invoke('dlg-delete-ok');
          await until(async () => (binFiles('$R').length === rvSongs ? 1 : null));
        }
        const r = binFiles('$R');
        if (r.length !== rvSongs) return `la papelera falsa tiene ${r.length} (esperaba ${rvSongs})`;
        const iOf = (f) => f.replace(/\$R([^\\/]*)$/, '$$I$1');
        // one emptied from the bin, one put back with Windows' «Restaurar»
        fs.unlinkSync(r[0]); fs.unlinkSync(iOf(r[0]));
        const back = originalOf(iOf(r[1]));
        fs.renameSync(r[1], back); fs.unlinkSync(iOf(r[1]));
        await reopenTrash();
        const want = rvSongs - 2;
        const m = await until(async () => { const x = await mus(); return x.trash?.length === want ? x : null; });
        if (!m) return `Eliminadas tiene ${(await mus()).trash?.length} (esperaba ${want})`;
        const bad = [];
        if (m.trash.some((d) => /ya no está/.test(d.meta))) bad.push('quedan filas «ya no está en la Papelera»');
        if (String(m.side?.deleted) !== String(want)) bad.push(`la barra dice Eliminadas ${m.side?.deleted}`);
        await native.invoke('mv-songs');
        const s = await until(async () => { const x = await mus(); return x.rows === 1 ? x : null; });
        if (!s) bad.push(`Todo tiene ${(await mus()).rows} (esperaba el restaurado)`);
        await native.invoke('mv-deleted');
        return bad.join(' · ');
      });
      await check('C1024 nativo: Eliminadas elige varias («Quitar de la lista (2)») y «Vaciar» pregunta cuántas y que es para siempre', async () => {
        await closeAll();
        const n0 = (await until(async () => { const x = await mus(); return x.kind === 'Deleted' && x.trash?.length ? x : null; }))?.trash.length ?? 0;
        if (!n0) return 'Eliminadas vacía';
        const bad = [];
        const rBefore = binFiles('$R').length;
        await native.invoke('trash-0-check');
        await native.invoke('trash-1-check');
        if ((await mus()).selected !== 2) bad.push(`${(await mus()).selected} elegidas`);
        if (!/\(2\)/.test(await text('trash-sel-forget'))) bad.push(`el botón dice «${await text('trash-sel-forget')}»`);
        await native.invoke('trash-sel-forget');
        const m = await until(async () => { const x = await mus(); return x.trash?.length === n0 - 2 ? x : null; });
        if (!m) bad.push(`quedan ${(await mus()).trash?.length} (esperaba ${n0 - 2})`);
        if (binFiles('$R').length !== rBefore) bad.push('«Quitar de la lista» tocó la papelera');
        await native.invoke('trash-empty');
        if (!(await until(async () => node(await native.tree(), 'dlg-trash-empty-ok'), 3000))) return [...bad, '«Vaciar» no preguntó'].join(' · ');
        const said = await text('dlg-trash-empty-text');
        if (!said.includes(String(n0 - 2)) || !/para siempre/.test(said)) bad.push(`la pregunta dice «${said}»`);
        await native.invoke('dlg-trash-empty-ok');
        const e = await until(async () => { const x = await mus(); return (x.trash?.length ?? 1) === 0 ? x : null; });
        if (!e) bad.push(`después de vaciar quedan ${(await mus()).trash?.length}`);
        // only the two forgotten ones stay in the bin (they were never Bakin's to delete)
        if (binFiles('$R').length !== 2) bad.push(`la papelera falsa tiene ${binFiles('$R').length} (esperaba 2)`);
        if (e && e.side?.deleted !== null) bad.push(`la barra dice Eliminadas ${e.side?.deleted}`);
        return bad.join(' · ');
      });
      await check('nativo: sin pánicos ni errores (revisión con datos reales)', noProblems);
      await close();
    }

    // ---- The library at the user's size (2026-12-09, QA C1020–C1022): the sample with 5181 songs.
    // The sidebar knows every list's total before it's opened; a radio made goes on top of Mixes,
    // and past six the rest fold under «Ver todos (N)».
    await open('biblio', [], { BAKIN_SAMPLE_SONGS: '5181' });
    if (probe && probe.name === 'biblio') {
      const mus = async () => (await native.state()).published?.music ?? {};
      const until = async (f, ms = 8000) => { for (let i = 0; i < ms / 100; i++) { const v = await f(); if (v) return v; await sleep(100); } return null; };
      const closeAll = async () => { for (let i = 0; i < 4 && (await native.state()).dialogs.length; i++) { await native.keys('escape'); await sleep(150); } };
      await native.resize(1280, 820);
      await check('C1020 nativo: la barra sabe cuántos temas tiene cada lista antes de abrirla (5181 temas), y sigue bien después de borrar y vaciar', async () => {
        const first = await until(async () => { const x = await mus(); return x.side ? x : null; });
        if (!first) return 'sin los números de la barra';
        const side = { ...first.side };
        const bad = [];
        if (side.songs !== '5181') bad.push(`Todo dice ${side.songs}`);
        for (const k of ['songs', 'favorites', 'top', 'recent', 'added', 'never', 'artists', 'albums']) {
          if (side[k] === null || side[k] === undefined) { bad.push(`${k} sin número antes de abrirla`); continue; }
          await native.invoke(`mv-${k}`);
          const groups = k === 'artists' || k === 'albums';
          const want = groups ? 'Groups' : 'Songs';
          const m = await until(async () => { const x = await mus(); return x.kind === want && (groups ? x.groups : x.rows) > 0 && x.title?.length ? x : null; });
          if (!m) { bad.push(`${k} no cargó`); continue; }
          const shown = parseInt(await text('lib-count'), 10);
          if (String(shown) !== side[k]) bad.push(`${k}: la barra decía ${side[k]} y la lista tiene ${shown}`);
          if (m.side[k] !== side[k]) bad.push(`${k}: la barra cambió de ${side[k]} a ${m.side[k]} al abrirla`);
        }
        // a change: everything deleted, then «Vaciar»; the numbers follow at once
        await native.invoke('mv-songs');
        await until(async () => ((await mus()).rows === 5181 ? 1 : null));
        await native.keys('ctrl-a');
        await native.keys('delete');
        if (await until(async () => node(await native.tree(), 'dlg-delete-ok'), 3000)) {
          await native.invoke('dlg-delete-ok');
          const d = await until(async () => { const x = await mus(); return x.side?.deleted === '5181' ? x : null; });
          if (!d) bad.push(`después de borrar, Eliminadas dice ${(await mus()).side?.deleted}`);
          else if (d.side.songs !== '0' || d.side.added !== '0') bad.push(`después de borrar, Todo ${d.side.songs} / Agregadas ${d.side.added}`);
          await native.invoke('mv-deleted');
          await until(async () => ((await mus()).trash?.length === 5181 ? 1 : null));
          await native.invoke('trash-empty');
          if (await until(async () => node(await native.tree(), 'dlg-trash-empty-ok'), 3000)) {
            await native.invoke('dlg-trash-empty-ok');
            if (!(await until(async () => ((await mus()).side?.deleted === null ? 1 : null)))) bad.push(`después de vaciar, Eliminadas dice ${(await mus()).side?.deleted}`);
          } else bad.push('«Vaciar» no preguntó');
        } else bad.push('borrar no preguntó');
        await closeAll();
        return bad.slice(0, 6).join(' · ');
      });
      await check('nativo: sin pánicos ni errores (biblioteca de 5181)', noProblems);
      await close();
    }
    await open('mixes', [], { BAKIN_SAMPLE_SONGS: '5181' });
    if (probe && probe.name === 'mixes') {
      const mus = async () => (await native.state()).published?.music ?? {};
      const until = async (f, ms = 8000) => { for (let i = 0; i < ms / 100; i++) { const v = await f(); if (v) return v; await sleep(100); } return null; };
      const rowNodes = (t) => t.nodes.filter((n) => /^row-s\d+$/.test(n.id));
      const shownMixes = (t) => t.nodes.filter((n) => /^mix-/.test(n.id) && !/-remove$/.test(n.id));
      await native.resize(1280, 1000);
      await check('C1021/C1022 nativo: una radio nueva aparece arriba en Mixes aunque haya muchas; «Ver todos (N)» muestra el resto y ✕ la quita', async () => {
        const bad = [];
        const made = [];
        for (let i = 1; i <= 7; i++) {
          await native.invoke('mv-songs');
          const rows = await until(async () => { const r = rowNodes(await native.tree()); return r.length > i ? r : null; });
          if (!rows) { bad.push('sin filas'); break; }
          await native.mouse(rows[i].id, 'right');
          if (!(await until(async () => node(await native.tree(), 'row-radio'), 3000))) { await native.keys('escape'); bad.push(`radio ${i}: sin «Radio desde este tema»`); break; }
          await native.invoke('row-radio');
          const m = await until(async () => { const x = await mus(); return /^Radio de «/.test(x.title ?? '') && x.rows > 0 ? x : null; }, 4000);
          if (!m) { bad.push(`radio ${i}: no abrió`); break; }
          // the new one is the first mix in the sidebar, and the one open
          const t = await native.tree();
          const top = shownMixes(t)[0];
          if (!top || !/^mix-song-radio:/.test(top.id) || top.label !== m.title) bad.push(`radio ${i}: arriba está «${top?.label}» (${top?.id})`);
          if (made.includes(top?.id)) bad.push(`radio ${i}: repetida`);
          made.push(top?.id);
        }
        const all = (await mus()).mixes?.length ?? 0;
        if (all !== 9) bad.push(`${all} mixes (esperaba 2 + 7 radios)`);
        let t = await native.tree();
        if (shownMixes(t).length !== 6) bad.push(`la barra muestra ${shownMixes(t).length} mixes (esperaba 6)`);
        const more = node(t, 'mixes-more');
        if (!more || !more.label?.includes(`(${all})`)) bad.push(`«Ver todos»: «${more?.label}»`);
        else {
          await native.invoke('mixes-more');
          t = await until(async () => { const x = await native.tree(); return shownMixes(x).length === all ? x : null; }, 3000) ?? await native.tree();
          if (shownMixes(t).length !== all) bad.push(`con «Ver todos» se ven ${shownMixes(t).length}`);
          if (node(t, 'mixes-more')?.label !== 'Ver menos') bad.push(`dice «${node(t, 'mixes-more')?.label}»`);
        }
        // ✕ on the newest radio: it goes, and the list it showed goes back to Todo
        const last = made[made.length - 1];
        if (last && node(t, `${last}-remove`)) {
          await native.invoke(`${last}-remove`);
          const gone = await until(async () => { const x = await mus(); return x.mixes?.length === all - 1 ? x : null; }, 3000);
          if (!gone) bad.push('✕ no quitó la radio');
          else if (gone.title !== 'Todo') bad.push(`después de quitarla quedó en «${gone.title}»`);
        } else bad.push('la radio no tiene ✕');
        // Bakin's own mixes have no ✕
        if (node(await native.tree(), 'mix-daily-remove')) bad.push('«Mix del día» tiene ✕');
        return bad.slice(0, 6).join(' · ');
      });
      await check('nativo: sin pánicos ni errores (mixes)', noProblems);
      await close();
    }

    // ---- MusicBrainz and LRCLIB, native (PLAN-1.0 β part 7, QA C560–C570): the real library
    // (BAKIN_SAMPLE=0) on three generated songs (tests/fixtures/core/audio), the services answered
    // from recorded fixtures (BAKIN_NET_FIXTURES: lookups.json; every request lands in
    // requests.jsonl): never the network. The settings start off.
    const luHome = path.join(work, 'home-lookups');
    const luRoot = path.join(work, 'lookups-dl');
    const luMusic = path.join(luRoot, 'Música');
    const luFx = path.join(work, 'net-lookups');
    for (const d of [luHome, luMusic, luFx]) fs.mkdirSync(d, { recursive: true });
    fs.writeFileSync(path.join(luHome, 'ui-settings.json'), JSON.stringify({ out_dir: luRoot, musicbrainz: false, lyrics_online: false }));
    fs.writeFileSync(path.join(luMusic, '.bakin-media.json'), '{"preset": "Música"}');
    const audioFx = (n) => new URL(`../tests/fixtures/core/audio/${n}`, import.meta.url);
    // Perfecto (Gamma), Ogg (Delta · Tres) and Viejo (Zeta · Uno): 1 s each
    for (const [from, to] of [['Perfecto.flac', 'Perfecto.flac'], ['Vorbis.ogg', 'Vorbis.ogg'], ['Zeta - Viejo [aaaaaaaaaaa].mp3', 'Zeta - Viejo.mp3']]) fs.copyFileSync(audioFx(from), path.join(luMusic, to));
    const R1 = '11111111-aaaa-4aaa-8aaa-111111111111', R2 = '22222222-aaaa-4aaa-8aaa-222222222222', R3 = '33333333-aaaa-4aaa-8aaa-333333333333';
    const rec = (id, title, artist, album, rel, date) => ({ id, score: 100, title, length: 1000, 'artist-credit': [{ name: artist }], releases: [{ id: rel, title: album, status: 'Official', date, 'release-group': { 'primary-type': 'Album' } }] });
    fs.writeFileSync(path.join(luFx, 'cover-r1.png'), png(64, 64, [180, 60, 90]));
    fs.writeFileSync(path.join(luFx, 'cover-r3.png'), png(64, 64, [60, 160, 90]));
    const MB = 'https://musicbrainz.org/ws/2/recording', CAA = 'https://coverartarchive.org/release';
    fs.writeFileSync(path.join(luFx, 'lookups.json'), JSON.stringify([
      // Perfecto: two matches, both replacing the artist the user has → «revisar»
      { url: MB, has: ['recording:"Perfecto"'], body: { recordings: [rec('rec-p1', 'Perfecto', 'Gamma & Coro', 'Disco de prueba', R1, '2019-05-01'), rec('rec-p2', 'Perfecto (en vivo)', 'Gamma & Coro', 'En vivo de prueba', R2, '2021')] } },
      // Ogg: the same title and artist, the album and year added → ticked
      { url: MB, has: ['recording:"Ogg"'], body: { recordings: [rec('rec-o1', 'Ogg', 'Delta', 'Tres', R3, '2020-01-01')] } },
      // Viejo: MusicBrainz is busy
      { url: MB, has: ['recording:"Viejo"'], status: 503 },
      { url: `${CAA}/${R1}/front-500`, file: 'cover-r1.png', content_type: 'image/png' },
      { url: `${CAA}/${R3}/front-500`, file: 'cover-r3.png', content_type: 'image/png' },
      // LRCLIB: Perfecto has synced lyrics, Ogg has none, Viejo can't be reached
      { url: 'https://lrclib.net/api/search', has: ['track_name=Perfecto'], body: [{ id: 1, trackName: 'Perfecto', artistName: 'Gamma', duration: 1, instrumental: false, plainLyrics: 'línea de prueba\nsegunda línea', syncedLyrics: '[00:00.10]línea de prueba\n[00:00.60]segunda línea' }] },
      { url: 'https://lrclib.net/api/get', has: ['track_name=Ogg'], status: 404 },
      { url: 'https://lrclib.net/api/search', has: ['track_name=Ogg'], body: [] },
      { url: 'https://lrclib.net/api/get', has: ['track_name=Viejo'], error: 'offline' },
    ]));
    const luRequests = () => { try { return fs.readFileSync(path.join(luFx, 'requests.jsonl'), 'utf8').split('\n').filter(Boolean).map((l) => JSON.parse(l)); } catch { return []; } };
    const luSettings = () => JSON.parse(fs.readFileSync(path.join(luHome, 'ui-settings.json'), 'utf8'));
    await open('lookups', [], { BAKIN_SAMPLE: '0', BAKIN_NET_FIXTURES: luFx });
    if (probe && probe.name === 'lookups') {
      const mus = async () => (await native.state()).published?.music ?? {};
      const until = async (f, ms = 6000) => { for (let i = 0; i < ms / 100; i++) { const v = await f(); if (v) return v; await sleep(100); } return null; };
      const rowOf = async (title) => (await native.tree()).nodes.find((n) => /^row-/.test(n.id) && !/-(tick|fav|upgrade|menu)$/.test(n.id) && `${n.label ?? ''} ${n.text ?? ''}`.includes(title))?.id;
      const closeAll = async () => { for (let i = 0; i < 4 && (await native.state()).dialogs.length; i++) { await native.keys('escape'); await sleep(150); } };
      const openClean = async (titles) => {
        await closeAll();
        await native.invoke('mv-songs');
        if ((await mus()).selecting) await native.keys('escape');
        await until(async () => (await mus()).rows === 3);
        for (const tt of titles) { const r = await rowOf(tt); if (r) await native.invoke(`${r}-tick`); }
        // with a selection, from its «⋯»; without one, from the list's
        await native.invoke((await mus()).selecting ? 'sel-more' : 'mus-more');
        await native.invoke((await mus()).selecting ? 'sel-clean' : 'mus-clean');
        return until(async () => (await mus()).dialog === 'dlg-clean');
      };
      const play = async (title) => {
        await closeAll();
        if ((await mus()).selecting) await native.keys('escape');
        const r = await rowOf(title);
        if (!r) return false;
        await native.invoke(r);
        // the songs last a second: «repetir uno» keeps it the song playing
        for (let i = 0; i < 3 && (await mus()).player.repeat !== 'one'; i++) await native.keys('r');
        return until(async () => { const m = await mus(); return m.player.id && `row-${m.player.id}` === r; }, 4000);
      };
      await native.resize(1280, 840);
      await native.invoke('view-music');
      await check('C560 nativo: con MusicBrainz y LRCLIB apagados no sale nada; Bakin dice qué mandaría y pregunta', async () => {
        const bad = [];
        if (!(await openClean(['Perfecto', 'Ogg']))) return `no abrió «Limpiar títulos y artistas»: ${(await mus()).dialog}`;
        await native.invoke('dlg-clean-mb');
        const ask = await until(async () => node(await native.tree(), 'dlg-clean-mb-ask'), 3000);
        if (!ask) bad.push('«Buscar en MusicBrainz» apagado no explicó qué se manda');
        else if (!/título, el artista y la duración/.test(ask.text ?? ask.label ?? '')) bad.push(`la explicación dice «${ask.text}»`);
        await native.invoke('dlg-clean-mb-no');
        if (node(await native.tree(), 'dlg-clean-mb-ask')) bad.push('«Ahora no» no la cerró');
        await closeAll();
        if (!(await play('Perfecto'))) return `${bad.join(' · ')} · no sonó Perfecto`;
        await native.invoke('player-lyrics');
        await until(async () => node(await native.tree(), 'lyrics-fetch'), 3000);
        await native.invoke('lyrics-fetch');
        const dlg = await until(async () => (await mus()).dialog === 'dlg-lyrics-online', 3000);
        if (!dlg) bad.push(`«Buscar en LRCLIB» apagado no preguntó (${(await mus()).dialog})`);
        await native.keys('escape');
        const s = luSettings();
        if (s.musicbrainz || s.lyrics_online) bad.push(`se prendió solo: ${JSON.stringify(s)}`);
        if (luRequests().length) bad.push(`salieron ${luRequests().length} pedidos con todo apagado`);
        return bad.join(' · ');
      });
      await check('C561 nativo: «Prender y buscar» consulta MusicBrainz uno por segundo, con su nombre y solo título, artista y duración', async () => {
        const bad = [];
        if (!(await openClean(['Perfecto', 'Ogg']))) return 'no abrió el diálogo';
        await native.invoke('dlg-clean-mb');
        await until(async () => node(await native.tree(), 'dlg-clean-mb-yes'), 3000);
        await native.invoke('dlg-clean-mb-yes');
        if (!luSettings().musicbrainz) bad.push('no quedó prendido «Consultar MusicBrainz»');
        const done = await until(async () => { const c = (await mus()).clean; return c && !c.running && /encontrados/.test(c.status) ? c : null; }, 15000);
        if (!done) return `${bad.join(' · ')} · no terminó: ${JSON.stringify((await mus()).clean)}`;
        if (!/2 de 2/.test(done.status)) bad.push(`estado «${done.status}»`);
        const reqs = luRequests();
        const mb = reqs.filter((r) => /musicbrainz\.org|coverartarchive\.org/.test(r.url));
        if (mb.length !== 4) bad.push(`${mb.length} pedidos (2 búsquedas y 2 portadas): ${mb.map((r) => r.url).join(', ')}`);
        for (let i = 1; i < mb.length; i++) if (mb[i].t - mb[i - 1].t < 0.95) bad.push(`dos pedidos a ${Math.round((mb[i].t - mb[i - 1].t) * 1000)} ms`);
        if (mb.some((r) => !/^Bakin\/\S+ \( https:\/\/github\.com\/BladeHoly\/bakin \)$/.test(r.user_agent))) bad.push(`User-Agent ${mb[0]?.user_agent}`);
        for (const r of mb.filter((x) => x.url.endsWith('/recording'))) {
          if (!/^query=recording:"[^"]+" AND artist:"[^"]+" AND dur:\[\d+ TO \d+\]&fmt=json&limit=5$/.test(r.query)) bad.push(`manda de más: ${r.query}`);
          if (/\.flac|\.ogg|lookups-dl|Música/.test(r.query)) bad.push('mandó un nombre de archivo o una carpeta');
        }
        if (reqs.some((r) => /lrclib/.test(r.url))) bad.push('pidió letras sin que se las pidan');
        return bad.join(' · ');
      });
      await check('C562 nativo: lo que solo completa viene tildado; lo que cambia tus tags dice «revisar»; varias opciones', async () => {
        const c = (await mus()).clean;
        if (!c) return 'el diálogo no está';
        const bad = [];
        const o = c.rows.find((r) => r.after[0] === 'Ogg');
        const p = c.rows.find((r) => /^Perfecto/.test(r.after[0]));
        if (!o || !o.ticked || o.review || o.year !== '2020' || !o.cover) bad.push(`Ogg: ${JSON.stringify(o)}`);
        if (!p || p.ticked || !p.review || p.alts !== 2 || !p.cover) bad.push(`Perfecto: ${JSON.stringify(p)}`);
        const i = c.rows.indexOf(p);
        await native.invoke(`dlg-clean-alt${i}`);
        const p2 = (await mus()).clean.rows[i];
        if (p2.after[0] !== 'Perfecto (en vivo)' || p2.cover || p2.alt !== 1) bad.push(`«Otra opción»: ${JSON.stringify(p2)}`);
        await native.invoke(`dlg-clean-alt${i}`);
        if ((await mus()).clean.rows[i].alt !== 0) bad.push('«Otra opción» no vuelve a la primera');
        return bad.join(' · ');
      });
      await check('C563 nativo: «Aplicar» escribe tags y portada con su respaldo; un tema cambiado afuera no se toca; «Deshacer» los vuelve', async () => {
        const c = (await mus()).clean;
        if (!c) return 'el diálogo no está';
        const bad = [];
        const i = c.rows.findIndex((r) => /^Perfecto/.test(r.after[0]));
        await native.invoke(`dlg-clean-${i}`);  // the user looked: Perfecto too
        // Perfecto's file changes outside Bakin after the list was read
        const pf = path.join(luMusic, 'Perfecto.flac');
        const before = { ogg: fs.statSync(path.join(luMusic, 'Vorbis.ogg')).mtimeMs };
        fs.utimesSync(pf, new Date(), new Date(Date.now() + 5000));
        await native.invoke('dlg-clean-apply');
        const toast = await until(async () => (await mus()).toasts.find((x) => /corregido/.test(x)), 5000);
        if (!toast) return `sin el aviso: ${JSON.stringify((await mus()).toasts)}`;
        if (!/^1 tema corregido\. 1 no: Cambió fuera de Bakin/.test(toast)) bad.push(`el aviso dice «${toast}»`);
        const backup = path.join(luHome, 'library', 'tags-backup.jsonl');
        const lines = fs.existsSync(backup) ? fs.readFileSync(backup, 'utf8').split('\n').filter(Boolean).map((l) => JSON.parse(l)) : [];
        if (lines.length !== 1 || !/Vorbis\.ogg$/.test(lines[0]?.path ?? '') || !lines[0].cover_changed) bad.push(`respaldo: ${JSON.stringify(lines)}`);
        if (fs.statSync(path.join(luMusic, 'Vorbis.ogg')).mtimeMs === before.ogg) bad.push('Vorbis.ogg no se escribió');
        // «Deshacer lo último (1)» from the dialog
        if (!(await openClean([]))) return `${bad.join(' · ')} · no volvió a abrir`;
        if (!node(await native.tree(), 'dlg-clean-undo')) return `${bad.join(' · ')} · falta «Deshacer lo último»`;
        await native.invoke('dlg-clean-undo');
        await until(async () => (await mus()).toasts.some((x) => /como estaba/.test(x)), 4000);
        const after = fs.readFileSync(backup, 'utf8').split('\n').filter(Boolean).map((l) => JSON.parse(l));
        if (!after.every((r) => r.undone)) bad.push('el respaldo no quedó deshecho');
        return bad.join(' · ');
      });
      await check('C564 nativo: MusicBrainz ocupado (503) para la búsqueda y no se vuelve a pedir hasta el minuto', async () => {
        const bad = [];
        if (!(await openClean(['Viejo']))) return 'no abrió el diálogo';
        const n0 = luRequests().length;
        await native.invoke('dlg-clean-mb');
        const done = await until(async () => { const c = (await mus()).clean; return c && !c.running && c.status && !/^MusicBrainz: 0/.test(c.status) ? c : null; }, 8000);
        if (!done || !/pidió esperar/.test(done.status)) bad.push(`estado: ${JSON.stringify(done ?? (await mus()).clean)}`);
        const n1 = luRequests().length;
        if (n1 - n0 !== 1) bad.push(`${n1 - n0} pedidos (uno, sin reintentos)`);
        await native.invoke('dlg-clean-mb');
        await sleep(600);
        if (luRequests().length !== n1) bad.push('volvió a pedir dentro del minuto');
        if (!(await mus()).toasts.some((x) => /pidió esperar/.test(x))) bad.push(`sin aviso al reintentar: ${JSON.stringify((await mus()).toasts)}`);
        await closeAll();
        return bad.join(' · ');
      });
      await check('C565 nativo: «Buscar en LRCLIB» pregunta una vez, encuentra la letra y la guarda junto al tema como el motor', async () => {
        const bad = [];
        if (!(await play('Perfecto'))) return 'no sonó Perfecto';
        if (!(await mus()).lyrics) await native.invoke('player-lyrics');
        await until(async () => node(await native.tree(), 'lyrics-fetch'), 3000);
        await native.invoke('lyrics-fetch');
        if (!(await until(async () => (await mus()).dialog === 'dlg-lyrics-online', 3000))) return 'no preguntó';
        await native.invoke('dlg-lyrics-online-ok');
        if (!luSettings().lyrics_online) bad.push('no quedó prendido «Buscar letras en LRCLIB»');
        const lrc = path.join(luMusic, 'Perfecto.lrc');
        if (!(await until(async () => fs.existsSync(lrc), 6000))) return `${bad.join(' · ')} · no quedó Perfecto.lrc`;
        const body = fs.readFileSync(lrc);
        if (body[0] === 0xef) bad.push('con BOM');
        if (body.toString('utf8') !== '[00:00.10]línea de prueba\n[00:00.60]segunda línea') bad.push(`dice «${body}»`);
        const shown = await until(async () => (await mus()).lyrics_state?.has === true, 4000);
        if (!shown) bad.push(`el panel no la muestra: ${JSON.stringify((await mus()).lyrics_state)}`);
        const ly = luRequests().filter((r) => /lrclib/.test(r.url));
        if (ly.some((r) => !/^Bakin\/\S+ \(https:\/\/github\.com\/BladeHoly\/bakin\)$/.test(r.user_agent))) bad.push(`User-Agent ${ly[0]?.user_agent}`);
        if (ly.some((r) => !/^track_name=[^&]+&artist_name=[^&]+(&album_name=[^&]*&duration=\d+)?$/.test(r.query))) bad.push(`manda de más: ${ly.map((r) => r.query).join(' | ')}`);
        return bad.join(' · ');
      });
      await check('C566 nativo: sin letra en LRCLIB o sin conexión, el panel lo dice enseguida (sin colgarse)', async () => {
        const bad = [];
        if (!(await play('Ogg'))) return 'no sonó Ogg';
        await until(async () => node(await native.tree(), 'lyrics-fetch'), 3000);
        await native.invoke('lyrics-fetch');
        if (!(await until(async () => (await mus()).lyrics_state?.note === 'LRCLIB tampoco la tiene.', 5000))) bad.push(`Ogg: ${JSON.stringify((await mus()).lyrics_state)}`);
        if (!(await play('Viejo'))) return `${bad.join(' · ')} · no sonó Viejo`;
        await until(async () => node(await native.tree(), 'lyrics-fetch'), 3000);
        const t0 = Date.now();
        await native.invoke('lyrics-fetch');
        const off = await until(async () => /No se pudo conectar con LRCLIB/.test((await mus()).lyrics_state?.note ?? ''), 5000);
        if (!off) bad.push(`sin conexión: ${JSON.stringify((await mus()).lyrics_state)}`);
        else if (Date.now() - t0 > 3000) bad.push(`tardó ${Date.now() - t0} ms`);
        if (!(await mus()).toasts.some((x) => /No se pudo conectar con LRCLIB/.test(x))) bad.push('sin aviso');
        if (fs.existsSync(path.join(luMusic, 'Vorbis.lrc')) || fs.existsSync(path.join(luMusic, 'Zeta - Viejo.lrc'))) bad.push('guardó una letra que no había');
        return bad.join(' · ');
      });
      await check('C567 nativo: Configuración › General › «Qué sale de tu PC» nombra MusicBrainz, Cover Art Archive y LRCLIB con su estado', async () => {
        await closeAll();
        await native.invoke('btn-settings');
        await native.invoke('set-nav-general');
        const t = await until(async () => { const x = await native.tree(); return node(x, 'h-privacy') ? x : null; }, 3000);
        if (!t) return 'falta «Qué sale de tu PC»';
        const rows = t.nodes.filter((n) => /^set-privacy-\d+-who$/.test(n.id));
        const find = (who) => rows.find((n) => (n.text ?? n.label) === who)?.id.replace(/-who$/, '');
        const bad = [];
        // (what each one sends is PRIVACY's text, checked by cargo: welcome::tests)
        for (const [who, state] of [['MusicBrainz y Cover Art Archive', 'Prendido'], ['LRCLIB', 'Prendido'], ['Tu red de casa', 'Apagado']]) {
          const id = find(who);
          if (!id) { bad.push(`falta ${who}`); continue; }
          if (!node(t, `${id}-what`)) bad.push(`${who} sin qué manda`);
          if ((node(t, `${id}-state`)?.text ?? node(t, `${id}-state`)?.label) !== state) bad.push(`${who}: «${node(t, `${id}-state`)?.text}»`);
        }
        await closeAll();
        return bad.join(' · ');
      });
      await check('C176 nativo: nunca tuvo el primer plano (MusicBrainz y LRCLIB)', neverForeground);
      // B3: the web smoke's «Buscar duplicados…» (QA C85), natively: a copy of a song makes a
      // group, the best copy marked; closed without resolving (no Recycle Bin in a test)
      await check('C85 nativo: «Buscar duplicados…» agrupa la copia de un tema, marca la mejor y no borra nada al cerrar', async () => {
        const bad = [];
        await closeAll();
        const copy = path.join(luMusic, 'Perfecto copia.ogg');
        fs.copyFileSync(path.join(luMusic, 'Vorbis.ogg'), copy);
        await native.invoke('mv-songs');
        if ((await mus()).selecting) await native.keys('escape');
        // the folder's watcher brings it in; ↻ too
        const four = await until(async () => { if ((await mus()).rows === 4) return true; await native.invoke('btn-lib-refresh'); await sleep(900); return (await mus()).rows === 4; }, 20000);
        if (!four) { const m = await mus(); const there = fs.readdirSync(luMusic).join(', '); fs.rmSync(copy, { force: true }); return `la copia no apareció (${m.rows} temas en «${m.title}»; en la carpeta: ${there})`; }
        await native.invoke('mus-more');
        await native.invoke('mus-dupes');
        if (!(await until(async () => (await mus()).dialog === 'dlg-dupes', 4000))) bad.push(`no abrió: ${(await mus()).dialog}`);
        else {
          const t = await native.tree();
          if (!node(t, 'dlg-dupes-g0')) bad.push(`sin el grupo: «${node(t, 'dlg-dupes-lead')?.text ?? node(t, 'dlg-dupes-lead')?.label}»`);
          if (!node(t, 'dlg-dupes-0-0') || !node(t, 'dlg-dupes-0-1')) bad.push('el grupo no tiene las dos copias');
          if (node(t, 'dlg-dupes-apply')?.enabled === false) bad.push('«Dejar uno de cada grupo» apagado');
          await native.invoke('dlg-dupes-close');
        }
        if (!fs.existsSync(copy) || !fs.existsSync(path.join(luMusic, 'Vorbis.ogg'))) bad.push('cerrar borró algo');
        fs.rmSync(copy, { force: true });
        await until(async () => { if ((await mus()).rows === 3) return true; await native.invoke('btn-lib-refresh'); await sleep(900); return (await mus()).rows === 3; }, 20000);
        return bad.join(' · ');
      });
      await check('nativo: sin pánicos ni errores (MusicBrainz y LRCLIB)', noProblems);
      await close();
    }

    // ---- β B3 (QA C530–C532): the native app is the product. With no flag it opens the real
    // library, player and queue (the sample is a test copy's BAKIN_SAMPLE=1), and a 0.24 user's
    // data folder (written by the Tauri app and its engine) opens as it was: the view, hotkeys,
    // follows, presets, the daily limit and a waiting job with its hold. Nothing here downloads
    // (the job is held) or goes online (the hub's fixtures).
    const oldHome = path.join(work, 'home-024');
    const oldDl = path.join(work, 'descargas-024');
    fs.mkdirSync(oldHome, { recursive: true });
    fs.writeFileSync(path.join(oldHome, 'ui-settings.json'), JSON.stringify({ out_dir: oldDl, lang: 'es' }));
    fs.writeFileSync(path.join(oldHome, 'ui-state.json'), JSON.stringify({ _v: 1, values: { view: 'photos', seenVersion: '0.24.1', 'wh.sort': 'toplist' }, web_import: 1762500000 }));
    fs.writeFileSync(path.join(oldHome, 'hotkeys.json'), JSON.stringify({ gaming: 'ctrl+shift+KeyG', mini: 'ctrl+alt+KeyM' }));
    fs.writeFileSync(path.join(oldHome, 'follows.json'), JSON.stringify({ _v: 1, follows: [{ id: 'f024', kind: 'media', url: 'https://www.youtube.com/playlist?list=PL024', title: 'Lista seguida en la 0.24', preset: 'bimusic', every_hours: 168, last_check: Date.now() / 1000, enabled: true, history: [] }] }));
    const repoRoot = path.resolve(path.dirname(new URL(import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, '$1')), '..');
    const pyQueue = JSON.parse(fs.readFileSync(path.join(repoRoot, 'tests', 'fixtures', 'core', 'queue', 'queue-python.json'), 'utf8'));
    const job024 = { ...pyQueue.items.find((i) => i.kind === 'media'), title: 'Tema que esperaba en la 0.24', url: 'https://www.youtube.com/watch?v=eeeeeeeeeee', root: oldDl };
    fs.writeFileSync(path.join(oldHome, 'queue.json'), JSON.stringify({ items: [job024], holds: { media: { until: 1900000000, reason: 'Pausado en la 0.24 (prueba)' } }, _v: 1 }));
    fs.writeFileSync(path.join(oldHome, 'media.json'), JSON.stringify({ presets: [{ ...job024.preset, id: 'mio024', name: 'Mi preset de la 0.24', builtin: false, folder: 'Mías' }], default_preset: 'mio024', daily_limit: 7, builtins_seen: [] }));
    {
      const sampleWas = process.env.BAKIN_SAMPLE;
      delete process.env.BAKIN_SAMPLE;  // no flag at all: what the installed Bakin runs
      Object.assign(process.env, { ...(fakeYt ? { BAKIN_FAKE_YTDLP: fakeYt } : {}), ...hubEnv });
      await open('024', []);
      for (const k of ['BAKIN_FAKE_YTDLP', ...Object.keys(hubEnv)]) delete process.env[k];
      if (sampleWas !== undefined) process.env.BAKIN_SAMPLE = sampleWas;
    }
    if (probe && probe.name === '024') {
      const sys024 = async (method, params = {}) => (await call('POST', '/system', { method, params })).result;
      await check('C530 nativo: sin ninguna variable abre la biblioteca, el reproductor y la cola reales (no la de muestra) y dice su versión', async () => {
        const bad = [];
        const info = await sys024('app_info');
        const ver = (await native.state()).published?.main?.version;
        // shown as the user names it (C700): 1.0.0-alpha.1 → α1.0.0, alpha.N → α1.0.0·N, else the version
        const am = /^(\d+\.\d+\.\d+)-alpha\.(\d+)$/.exec(info.version ?? '');
        const shown = am ? (am[2] === '1' ? `α${am[1]}` : `α${am[1]}·${am[2]}`) : info.version;
        if (ver !== shown) bad.push(`versión «${ver}», la app es ${info.version}`);
        if (ver === 'v0.25.0') bad.push('muestra la versión de la página de referencia');
        const st = await native.engine('get_state').catch((e) => ({ error: e.message }));
        if (!st.queue) bad.push(`sin cola: ${JSON.stringify(st).slice(0, 120)}`);
        const t = await native.tree();
        if (t.nodes.some((n) => /^Canción de muestra|^Sample song/.test(n.text ?? ''))) bad.push('canciones de muestra');
        return bad.join(' · ');
      });
      await check('C531 nativo: una carpeta de datos de la 0.24 abre tal cual: vista, atajos, seguidos, presets, límite y la cola en espera', async () => {
        const bad = [];
        const view = (await native.state()).published?.main?.view;
        if (view !== 'photos') bad.push(`vista ${view} (la 0.24 estaba en Imágenes)`);
        const hk = await sys024('hotkeys_get');
        const mini = (Array.isArray(hk) ? hk : hk?.hotkeys ?? []).find((h) => h.id === 'mini');
        if (mini?.combo !== 'ctrl+alt+KeyM') bad.push(`atajo del mini: ${JSON.stringify(mini)}`);
        const fl = JSON.stringify(await native.engine('follows_list'));
        if (!fl.includes('Lista seguida en la 0.24')) bad.push(`seguidos: ${fl.slice(0, 120)}`);
        const ms = await native.engine('media_settings');
        if (ms.default_preset !== 'mio024' || !(ms.presets ?? []).some((p) => p.name === 'Mi preset de la 0.24')) bad.push(`presets: ${ms.default_preset}`);
        if (ms.daily_limit !== 7) bad.push(`límite diario ${ms.daily_limit}`);
        const q = JSON.stringify((await native.engine('get_state')).queue);
        if (!q.includes('Tema que esperaba en la 0.24')) bad.push(`la cola: ${q.slice(0, 160)}`);
        if (!q.includes('Pausado en la 0.24')) bad.push('la pausa de la cola no siguió');
        if (fs.existsSync(oldDl) && fs.readdirSync(oldDl).length) bad.push('bajó algo con la cola en pausa');
        return bad.join(' · ');
      });
      await check('C532 nativo: la 1.0 escribe ui-state.json (ya es la app instalada) y conserva lo que dejó la 0.24', async () => {
        await native.invoke('view-music');
        const file = path.join(oldHome, 'ui-state.json');
        let v = {};
        for (let i = 0; i < 30; i++) { await sleep(100); try { v = JSON.parse(fs.readFileSync(file, 'utf8')).values ?? {}; } catch { /* mid-write */ } if (v.view === 'music') break; }
        const bad = [];
        if (v.view !== 'music') bad.push(`view ${v.view}`);
        if (v.seenVersion !== '0.24.1' || v['wh.sort'] !== 'toplist') bad.push(`se perdió lo de la 0.24: ${JSON.stringify(v)}`);
        return bad.join(' · ');
      });
      await check('C102 nativo: un Bakin usado (una carpeta de datos de la 0.24) nunca ve la bienvenida', async () => {
        const d = (await native.state()).dialogs;
        return d.includes('welcome') ? `abrió la bienvenida: ${JSON.stringify(d)}` : '';
      });
      await check('C176 nativo: nunca tuvo el primer plano (0.24)', neverForeground);
      await check('nativo: sin pánicos ni errores (0.24)', noProblems);
      await close();
    }

    // ---- Configuración, Apariencia and the first-run guide, native (PLAN-1.0 α7 part B, QA
    // C310–C321): a fresh data folder (so the guide shows: BAKIN_WELCOME=1), this binary's own queue
    // for Descargas' settings, and folders of the work dir for every picker (never the user's)
    const setHome = path.join(work, 'home-settings');
    const dlOld = path.join(work, 'dl-viejo');
    const dlNew = path.join(work, 'dl-nuevo');
    const musicPick = path.join(work, 'musica-prueba');
    fs.mkdirSync(path.join(dlOld, 'Música'), { recursive: true });
    fs.writeFileSync(path.join(dlOld, 'Música', '.bakin-media.json'), '{"preset": "Música"}');
    fs.writeFileSync(path.join(dlOld, 'Música', 'tema.mp3'), 'no es audio');
    fs.mkdirSync(path.join(dlOld, 'Mis cosas'), { recursive: true });
    fs.mkdirSync(dlNew, { recursive: true });
    fs.mkdirSync(musicPick, { recursive: true });
    if (fakeYt && fs.existsSync(fakeYt)) {
      Object.assign(process.env, { BAKIN_QUEUE: 'rust', BAKIN_FAKE_YTDLP: fakeYt, BAKIN_WELCOME: '1', BAKIN_FAKE_PICK: musicPick, BAKIN_FAKE_PICK_DL: `${dlOld};${dlNew}` });
      await open('settings', []);
      for (const k of ['BAKIN_QUEUE', 'BAKIN_FAKE_YTDLP', 'BAKIN_WELCOME', 'BAKIN_FAKE_PICK', 'BAKIN_FAKE_PICK_DL']) delete process.env[k];
    }
    if (probe && probe.name === 'settings') {
      const cfg = async () => (await native.state()).published?.settings ?? {};
      const dialogs = async () => (await native.state()).dialogs;
      const until = async (f, ms = 4000) => { for (let i = 0; i < ms / 100; i++) { const v = await f(); if (v) return v; await sleep(100); } return null; };
      // each check can run alone (SMOKE_ONLY): the guide out of the way, Configuración open on a section
      const ensure = async (sec) => {
        if ((await dialogs()).includes('welcome')) await native.invoke('welcome-skip');
        if (!(await dialogs()).includes('settings')) await native.invoke('btn-settings');
        if (sec) await native.invoke(`set-nav-${sec}`);
      };
      const settingsFile = () => { try { return JSON.parse(fs.readFileSync(path.join(setHome, 'ui-settings.json'), 'utf8')); } catch { return null; } };
      const allCloseSettings = async () => { for (let i = 0; i < 4 && (await dialogs()).length; i++) { await native.keys('escape'); await sleep(150); } };
      await native.resize(1280, 840);
      await check('C318 nativo: primer arranque, el idioma las veces que haga falta y la carpeta', async () => {
        if (!(await dialogs()).includes('welcome')) return `sin la bienvenida: ${JSON.stringify(await dialogs())}`;
        const bad = [];
        for (const [lang, next] of [['en', 'Next'], ['es', 'Siguiente'], ['en', 'Next'], ['es', 'Siguiente']]) {
          await native.invoke('welcome-lang');
          await native.invoke(`welcome-lang-opt-${lang}`);
          const label = node(await native.tree(), 'welcome-next')?.label;
          if (label !== next) bad.push(`${lang}: «${label}»`);
        }
        await native.invoke('welcome-out-pick');
        if (!(await until(async () => (await text('welcome-out')) === dlOld))) bad.push(`la carpeta no cambió: «${await text('welcome-out')}»`);
        return bad.join(' · ');
      });
      await check('C319 nativo: primer arranque, una carpeta de más se quita y el aviso de privacidad', async () => {
        const bad = [];
        await native.invoke('welcome-next');
        // C863: «Agregar una carpeta…» as wide as its words, not a bar across the guide
        const wt = await native.tree();
        const addW = node(wt, 'welcome-add')?.bounds?.w ?? 0;
        if (!addW || addW > 260) bad.push(`«Agregar una carpeta…» de ${Math.round(addW)} px`);
        await native.invoke('welcome-add');
        if (!(await until(async () => node(await native.tree(), 'welcome-folder-0-remove')))) return 'la carpeta agregada no aparece';
        await native.invoke('welcome-folder-0-remove');
        if (node(await native.tree(), 'welcome-folder-0')) bad.push('«Quitar» no la sacó');
        await native.invoke('welcome-next');
        await native.invoke('welcome-next');
        const t = await native.tree();
        const rows = t.nodes.filter((n) => /^privacy-\d+$/.test(n.id)).length;
        if (rows !== 8) bad.push(`${rows} filas de privacidad (8)`);
        if (node(t, 'welcome-next')?.label !== 'Empezar') bad.push(`el último paso dice «${node(t, 'welcome-next')?.label}»`);
        await native.invoke('welcome-next');
        if ((await dialogs()).includes('welcome')) bad.push('«Empezar» no la cerró');
        const f = settingsFile();
        if (!f) bad.push('no quedó ui-settings.json (volvería a aparecer)');
        else if (f.out_dir !== dlOld) bad.push(`out_dir ${f.out_dir}`);
        return bad.join(' · ');
      });
      await check('C310 nativo: Configuración, cada sección una vez y solo la suya', async () => {
        await ensure();
        if (!(await dialogs()).includes('settings')) return `no abrió: ${JSON.stringify(await dialogs())}`;
        const secs = ['general', 'appearance', 'wallpapers', 'music', 'keys', 'downloads', 'accounts', 'home', 'usage'];
        const bad = [];
        for (const s of secs) {
          await native.invoke(`set-nav-${s}`);
          const t = await native.tree();
          const shown = t.nodes.filter((n) => /^set-sec-/.test(n.id)).map((n) => n.id);
          if (shown.join() !== `set-sec-${s}`) bad.push(`${s}: ${shown.join(',')}`);
          if ((await cfg()).section !== s) bad.push(`${s}: publicó ${(await cfg()).section}`);
        }
        await native.invoke('set-nav-general');
        return bad.join(' · ');
      });
      await check('C311 nativo: Configuración sin nada cortado ni afuera a 1280/980/720', async () => {
        await ensure();
        const bad = [];
        for (const s of ['general', 'appearance', 'music', 'downloads', 'accounts']) {
          await native.invoke(`set-nav-${s}`);
          const p = await widthsProblems();
          if (p) bad.push(`${s}: ${p}`);
          await native.resize(1280, 840);
        }
        await native.invoke('set-nav-general');
        return bad.join(' | ');
      });
      await check('C311 nativo: Configuración, foco visible y mano en cada control (General)', async () => {
        // what the window has without Configuración: those aren't the dialog's stops
        if ((await dialogs()).includes('settings')) await native.keys('escape');
        const base = new Set((await native.tree()).nodes.map((n) => n.id));
        await ensure('general');
        const c = await cursorProblems();
        // the dialog keeps Tab inside: its own stops, once around
        const t = await native.tree();
        const d = node(t, 'settings')?.bounds;
        if (!d) return 'Configuración no está abierta';
        const inside = (b) => d && b.x >= d.x - 1 && b.y >= d.y - 1 && b.x + b.w <= d.x + d.w + 1 && b.y + b.h <= d.y + d.h + 1;
        const stopIds = t.nodes.filter((n) => n.interactive && n.visible && n.enabled !== false && n.tab_index !== null && inside(n.bounds) && !base.has(n.id)).map((n) => n.id);
        const stops = stopIds.length;
        const bad = [];
        const seen = new Set();
        for (let i = 0; i < stops + 2; i++) {
          const id = (await native.keys('tab')).focused;
          if (!id || seen.has(id)) continue;
          seen.add(id);
          if (t.nodes.find((n) => n.id === id)?.enabled === false) continue;
          const r = await native.ring(id);
          if (!r.visible) bad.push(`${id} fuera de la vista con el foco`);
          else if (r.changed < 12) bad.push(`${id} sin anillo de foco (${r.changed} px)`);
        }
        if (seen.size < stops) bad.push(`Tab recorrió ${seen.size} de ${stops} (sin: ${stopIds.filter((x) => !seen.has(x)).join(', ')})`);
        return [c && `cursor: ${c}`, bad.length && `anillo: ${bad.slice(0, 8).join(' · ')}`].filter(Boolean).join(' · ');
      });
      await check('C312 nativo (C93): portadas del catálogo y su tope, solo las claves del motor', async () => {
        await ensure('downloads');
        await native.invoke('perf-covers');
        const bad = [];
        let f = settingsFile();
        if (f?.catalog_covers !== false) bad.push(`catalog_covers ${f?.catalog_covers}`);
        const known = ['_v', 'out_dir', 'wallhaven_user', 'musicbrainz', 'catalog_hourly', 'catalog_covers', 'loudness_mode', 'loudness_preamp', 'lyrics_online', 'lyrics_beside', 'lan_enabled', 'lan_port', 'lang'];
        const extra = Object.keys(f || {}).filter((k) => !known.includes(k));
        if (extra.length) bad.push(`claves de más: ${extra.join(', ')}`);
        await native.invoke('perf-covers');
        f = settingsFile();
        if (f?.catalog_covers !== true) bad.push('no volvió a prenderse');
        return bad.join(' · ');
      });
      await check('C313 nativo: Apariencia, preajustes y «Personalizado» sobre glass-midas', async () => {
        await ensure('appearance');
        const bad = [];
        for (const [p, fill] of [['sobrio', 1], ['cristal', 0.25], ['transparente', 0.2], ['noche', 1], ['original', 1]]) {
          await native.invoke(`look-preset-${p}`);
          const l = (await cfg()).look;
          if (l?.preset !== p || Math.abs((l?.fill ?? 0) - fill) > 0.01) bad.push(`${p}: ${JSON.stringify(l)}`);
        }
        await native.invoke('look-preset-custom');
        const t = await native.tree();
        for (const id of ['look-window', 'look-amount', 'look-glass', 'look-blur', 'look-thickness', 'look-tint', 'look-saturation', 'look-ground']) if (!node(t, id)) bad.push(`falta ${id}`);
        await native.invoke('look-glass-solid');
        if ((await cfg()).look?.glass !== 'solid') bad.push('el vidrio no pasó a sólido');
        await native.invoke('look-preset-original');
        const shot = await native.screenshot();
        if (!(shot.lit > 0.5)) bad.push(`la captura salió negra (${Math.round(shot.lit * 100)} %)`);
        return bad.join(' · ');
      });
      await check('C980 nativo: la raíz de la ventana no pinta nada debajo de Bakin (lo que tapaba el escritorio)', async () => {
        await ensure('appearance');
        const bad = [];
        try {
          await native.invoke('look-preset-transparente');
          const w = await until(async () => { const v = (await native.state()).published?.window_look; return v?.preset === 'transparente' ? v : null; });
          if (!w) return `sin el estado de la ventana: ${JSON.stringify((await native.state()).published?.window_look)}`;
          if (w.root_clear !== true) bad.push(`la raíz de gpui-kit pinta un fondo opaco: ${JSON.stringify(w)}`);
          if (w.appearance !== 'transparent') bad.push(`GPUI no limpia a transparente: ${w.appearance}`);
        } finally {
          await native.invoke('look-preset-original');
        }
        return bad.join(' · ');
      });
      await check('C981 nativo: cada preajuste cambia el fondo de la ventana en vivo (lo que Windows aceptó)', async () => {
        await ensure('appearance');
        const bad = [];
        const want = [['cristal', 'transparent', 'acrylic', 4], ['transparente', 'transparent', 'soft', 3], ['sobrio', 'opaque', 'none', 0], ['noche', 'opaque', 'none', 0], ['vivido', 'opaque', 'none', 0], ['original', 'opaque', 'none', 0]];
        try {
          for (const [p, appearance, backdrop, accent] of want) {
            await native.invoke(`look-preset-${p}`);
            const w = await until(async () => { const v = (await native.state()).published?.window_look; return v?.preset === p ? v : null; });
            if (!w || w.appearance !== appearance || w.backdrop !== backdrop || w.accent !== accent) bad.push(`${p}: ${JSON.stringify(w)}`);
            if (p === 'noche' && w?.base !== '000000ff') bad.push(`noche sin negro: ${w?.base}`);
          }
        } finally {
          await native.invoke('look-preset-original');
        }
        return bad.join(' · ');
      });
      await check('C1001 nativo: Cristal sigue siendo Cristal después de minimizar, ocultar, maximizar y los cambios del sistema', async () => {
        // the user, α1.0.0·8: «cuando minimizo pasa a ser como transparente totalmente, aunque lo
        // tenga en modo Cristal». Before each step the accent is taken off behind Bakin's back
        // (what DWM did); after it, Windows must have Cristal's acrylic again (the last accent
        // Windows took) and the window must still clear see-through with Cristal's fill.
        await ensure('appearance');
        const bad = [];
        const look = async () => (await native.state()).published?.window_look;
        try {
          await native.invoke('look-preset-cristal');
          const w0 = await until(async () => { const v = await look(); return v?.preset === 'cristal' ? v : null; });
          if (!w0 || w0.accent_now !== 4) return `Cristal no empezó con el acrílico: ${JSON.stringify(w0)}`;
          const scale = (await native.state()).window.scale;
          const vp = (await native.state()).window.viewport;
          const steps = [
            ['minimize', 'restore', 'restore'],
            ['hide', 'show', 'show'],
            ['maximize', null, 'maximize'],
            ['unmaximize', null, 'unmaximize'],
            ['theme', null, 'theme'],
            ['settings', null, 'settings'],
            ['composition', null, 'composition'],
          ];
          for (const [op, back, why] of steps) {
            const dropped = await native.window('drop_accent');
            if (dropped.accent_now !== 0) { bad.push(`no se pudo sacar el acrílico antes de ${op}: ${JSON.stringify(dropped)}`); continue; }
            let r = await native.window(op);
            if (op === 'minimize' && !r.iconic) bad.push('minimize: la ventana no se minimizó');
            if (op === 'hide' && r.shown) bad.push('hide: la ventana no se ocultó');
            if (op === 'maximize' && !r.zoomed) bad.push('maximize: la ventana no quedó maximizada');
            if (back) r = await native.window(back);
            if (r.iconic || !r.shown) bad.push(`${back ?? op}: la ventana no volvió (${JSON.stringify(r)})`);
            if (r.accent_now !== 4 || r.reapplied_after !== why) bad.push(`${op}${back ? `→${back}` : ''}: acento ${r.accent_now} después de «${r.reapplied_after}» (Cristal es 4, después de «${why}»)`);
          }
          // another monitor's scale and back (WM_DPICHANGED)
          await native.window('drop_accent');
          await native.dpi(Math.round(96 * scale) === 144 ? 120 : 144);
          let w = await native.window('state');
          await native.dpi(Math.round(96 * scale));
          await native.resize(vp.w, vp.h);
          if (w.reapplied_after !== 'dpi' || w.accent_now !== 4) bad.push(`dpi: acento ${w.accent_now} después de «${w.reapplied_after}» (Cristal es 4, después de «dpi»)`);
          // the window's own state after all that: still Cristal's
          w = await until(async () => { const v = await look(); return v?.preset === 'cristal' ? v : null; });
          if (!w || w.appearance !== 'transparent' || w.backdrop !== 'acrylic' || w.accent_now !== 4 || w.root_clear !== true || Math.abs((w.fill ?? 0) - 0.25) > 0.01) bad.push(`al final: ${JSON.stringify(w)}`);
          if (!(w?.reapplied >= steps.length)) bad.push(`se volvió a poner ${w?.reapplied} veces (al menos ${steps.length})`);
        } finally {
          await native.invoke('look-preset-original');
        }
        return bad.join(' · ');
      });
      await check('C1002 nativo: Sobrio (sin vidrio) también se mantiene opaco después de minimizar y ocultar', async () => {
        // the other side: an opaque look never picks up an accent on the way back
        await ensure('appearance');
        const bad = [];
        try {
          await native.invoke('look-preset-sobrio');
          const w0 = await until(async () => { const v = (await native.state()).published?.window_look; return v?.preset === 'sobrio' ? v : null; });
          if (!w0 || w0.appearance !== 'opaque' || w0.accent_now !== 0) return `Sobrio no empezó opaco: ${JSON.stringify(w0)}`;
          for (const [op, back] of [['minimize', 'restore'], ['hide', 'show'], ['maximize', 'unmaximize']]) {
            await native.window(op);
            const r = await native.window(back);
            if (r.accent_now !== 0) bad.push(`${op}→${back}: acento ${r.accent_now} (Sobrio es 0)`);
          }
        } finally {
          await native.invoke('look-preset-original');
        }
        return bad.join(' · ');
      });
      await check('C983 nativo: los preajustes son tarjetas con su vista previa y el nombre', async () => {
        await ensure('appearance');
        const t = await native.tree();
        const keys = ['original', 'cristal', 'transparente', 'vivido', 'sobrio', 'noche', 'custom'];
        const names = ['Bakin Original', 'Cristal', 'Transparente', 'Vívido', 'Sobrio', 'Noche / OLED', 'Personalizado'];
        const bad = [];
        keys.forEach((k, i) => { const n = node(t, `look-preset-${k}`); if (!n) bad.push(`falta ${k}`); else if (n.label !== names[i]) bad.push(`${k}: «${n.label}»`); else if (n.bounds.w < 100 || n.bounds.h < 70) bad.push(`${k} sin vista previa (${n.bounds.w}×${n.bounds.h})`); });
        await native.invoke('look-preset-noche');
        await native.invoke('look-preset-custom');
        const c = (await cfg()).look;
        if (c?.preset !== 'custom' || c?.glass !== 'frost') bad.push(`Personalizado no empezó de Noche: ${JSON.stringify(c)}`);
        await native.invoke('look-preset-original');
        return bad.join(' · ');
      });
      await check('C840 nativo: en Sobrio los paneles flotantes quedan al tinte sólido de glass-midas (88 %), nunca opacos', async () => {
        await ensure('appearance');
        const bad = [];
        // the panel the app drew last (published on each render), once it is of that kind and in that tier
        let seen = null;
        const panel = async (kind, tier) => until(async () => { seen = (await native.state()).published?.panel; return seen?.kind === kind && seen.tier === tier ? seen : null; });
        const solid = (p) => p && p.tint_alpha === 0.88 && p.alpha === 0.88 && !p.backed;
        try {
          await native.invoke('look-preset-sobrio');
          const d = await panel('dialog', 'solid');
          if (!solid(d)) bad.push(`diálogo en Sobrio: ${JSON.stringify(d ?? seen)}`);
          await native.invoke('look-preset-cristal');
          const c = await until(async () => { seen = (await native.state()).published?.panel; return seen?.kind === 'dialog' && seen.backed ? seen : null; });
          if (!c) bad.push(`diálogo en Cristal sin el color de base (C772): ${JSON.stringify(seen)}`);
          await native.invoke('look-preset-sobrio');
          await panel('dialog', 'solid');
          await native.keys('escape');
          await native.invoke('view-more');
          const m = await panel('menu', 'solid');
          await native.keys('escape');
          if (!solid(m)) bad.push(`menú en Sobrio: ${JSON.stringify(m ?? seen)}`);
        } finally {
          await ensure('appearance');
          await native.invoke('look-preset-original');
        }
        return bad.join(' · ');
      });
      await check('C314 nativo: «Refractar el escritorio» apagado y dice qué hace', async () => {
        await ensure('appearance');
        const c = await cfg();
        if (c.refract !== false) return `prendido sin pedirlo: ${c.refract}`;
        const t = await native.tree();
        if (!node(t, 'look-refract')) return 'sin el interruptor';
        if (!node(t, 'look-refract-note')) return 'sin la nota de qué captura';
        return '';
      });
      await check('C315 nativo: el fondo con el color de la portada', async () => {
        await ensure('appearance');
        await native.invoke('bg-tint');
        const before = (await cfg()).backdrop_builds;
        await native.keys('escape');
        await native.invoke('view-music');
        await native.invoke('mv-songs');
        const t = await native.tree();
        const row = t.nodes.find((n) => /^row-s\d+$/.test(n.id));
        if (!row) return 'sin temas para tocar';
        await native.mouse(row.id, 'double');
        const tint = await until(async () => { await native.invoke('btn-settings'); const c = await cfg(); await native.keys('escape'); return c.tint && c.backdrop_builds > before ? c : null; }, 8000);
        await native.invoke('btn-settings');
        await native.invoke('set-nav-appearance');
        await native.invoke('bg-tint');
        if (!tint) return 'el fondo no tomó el color';
        if (!(tint.backdrop_builds > before)) return `no se volvió a dibujar (${before} → ${tint.backdrop_builds})`;
        return '';
      });
      await check('C316 nativo: Atajos, grabar y Esc cancela sin cerrar Configuración', async () => {
        await ensure('keys');
        await native.invoke('hk-mini-key');
        if ((await cfg()).recording !== 'mini') return `no grabó: ${(await cfg()).recording}`;
        await native.keys('escape');
        const c = await cfg();
        if (c.recording) return 'Esc no canceló';
        if (!(await dialogs()).includes('settings')) return 'Esc cerró Configuración';
        return '';
      });
      await check('C317 nativo: otra carpeta de descargas pregunta, mueve solo lo de Bakin y se deshace', async () => {
        const v = (await cfg()).values ?? {};
        if (v.out_dir !== dlOld) return `la carpeta de prueba no está puesta (${v.out_dir}): no se toca nada`;
        await ensure('downloads');
        await native.invoke('btn-folder');
        const ask = await until(async () => (await cfg()).move_ask);
        if (!ask) return 'no preguntó';
        if (JSON.stringify(ask.folders) !== '["Música"]') return `carpetas: ${JSON.stringify(ask.folders)}`;
        // C864: «Ahora» / «Nueva» with Windows separators, however the folder was written
        const mt = await native.tree();
        for (const id of ['move-from', 'move-to']) {
          const l = node(mt, id)?.label ?? '';
          if (l.includes('/')) return `${id} con «/»: ${l}`;
        }
        await native.invoke('move-go');
        const moved = await until(async () => { const c = await cfg(); return !c.moving && c.last_move ? c : null; }, 15000);
        const bad = [];
        if (!moved) return `no terminó: ${JSON.stringify((await cfg()).note)}`;
        if (!fs.existsSync(path.join(dlNew, 'Música', 'tema.mp3'))) bad.push('Música no llegó');
        if (!fs.existsSync(path.join(dlOld, 'Mis cosas'))) bad.push('se llevó algo que no era de Bakin');
        if (settingsFile()?.out_dir !== dlNew) bad.push(`out_dir ${settingsFile()?.out_dir}`);
        await native.invoke('btn-undo-move');
        const back = await until(async () => { const c = await cfg(); return !c.moving && !c.last_move ? c : null; }, 15000);
        if (!back) bad.push('«Deshacer» no terminó');
        else if (!fs.existsSync(path.join(dlOld, 'Música', 'tema.mp3')) || settingsFile()?.out_dir !== dlOld) bad.push('«Deshacer» no la devolvió');
        return bad.join(' · ');
      });
      await check('C320 nativo: Música, volumen parejo al archivo y la salida al reproductor', async () => {
        await ensure('music');
        await native.invoke('ld-mode-track');
        const bad = [];
        if (settingsFile()?.loudness_mode !== 'track') bad.push(`loudness_mode ${settingsFile()?.loudness_mode}`);
        await native.invoke('ld-mode-off');
        for (let i = 0; i < 12 && !node(await native.tree(), 'out-device')?.visible; i++) await native.mouse('settings-body', 'wheel', -600);
        await native.invoke('out-device');
        await native.invoke('out-device-opt-sample-2');
        if ((await cfg()).audio?.device !== 'sample-2') bad.push(`salida ${(await cfg()).audio?.device}`);
        await native.invoke('out-device');
        await native.invoke('out-device-opt-');
        return bad.join(' · ');
      });
      await check('C321 nativo: Esc cierra Configuración y vuelve a abrir donde estaba', async () => {
        await native.keys('escape');
        if ((await dialogs()).includes('settings')) return 'Esc no la cerró';
        await native.invoke('btn-settings');
        const s = (await cfg()).section;
        await native.keys('escape');
        return s === 'music' ? '' : `abrió en ${s}`;
      });
      await check('C690 nativo: Configuración como la web: 50rem, secciones en columna con ícono también a 720, un solo alto, sin «Cerrar»', async () => {
        const bad = [];
        for (const w of [1280, 720]) {
          await native.resize(w, 840);
          await ensure('general');
          let t = await native.tree();
          const d = node(t, 'settings')?.bounds;
          if (!d) { bad.push(`${w}: no abrió`); continue; }
          if (w === 1280 && Math.abs(d.w - 800) > 2) bad.push(`ancho ${d.w} (800)`);
          if (node(t, 'settings-close')) bad.push(`${w}: tiene «Cerrar» (la web no)`);
          const navs = ['general', 'appearance', 'usage'].map((s) => node(t, `set-nav-${s}`)?.bounds);
          if (navs.some((b) => !b)) { bad.push(`${w}: faltan secciones`); continue; }
          if (navs[0].x !== navs[2].x || !(navs[2].y > navs[1].y && navs[1].y > navs[0].y)) bad.push(`${w}: las secciones no van en columna`);
          if (Math.abs(navs[0].w - 176) > 2) bad.push(`${w}: columna de ${navs[0].w} px (11rem)`);
          const h = d.h;
          await native.invoke('set-nav-usage');
          t = await native.tree();
          if (Math.abs((node(t, 'settings')?.bounds.h ?? 0) - h) > 1) bad.push(`${w}: el alto cambia con la sección (${h} → ${node(t, 'settings')?.bounds.h})`);
        }
        await native.resize(1280, 840);
        await native.invoke('set-nav-general');
        return bad.join(' · ');
      });
      await check('C691 nativo: la versión de verdad (no 0.1.0); en una ventana angosta, Configuración › General lleva a Novedades', async () => {
        // the version the brand shows (C530 checks it's the real one, as the user names it)
        const want = String((await native.state()).published?.main?.version ?? '').replace(/^v/, '');
        const bad = [];
        await native.resize(720, 840);
        await ensure('general');
        const v = await until(async () => text('set-version'), 3000);
        if (v !== `Bakin ${want}`) bad.push(`dice «${v}» (Bakin ${want})`);
        await native.invoke('set-news');
        if (!(await dialogs()).includes('news-dialog')) bad.push(`Novedades no abrió: ${JSON.stringify(await dialogs())}`);
        else if (!(await text('news-meta')).includes(want)) bad.push(`Novedades dice «${await text('news-meta')}»`);
        await native.keys('escape');
        await native.resize(1280, 840);
        await ensure('general');
        if (node(await native.tree(), 'set-version')) bad.push('a 1280 la versión ya está arriba: no va en General');
        return bad.join(' · ');
      });
      await check('C692 nativo: los avisos van en una sola pila (tres, uno sobre otro, centrados)', async () => {
        await native.keys('escape');
        await native.action('bakin::ProbeToasts');
        const t = await native.tree();
        const ts = t.nodes.filter((n) => /^music-toast-\d+$/.test(n.id)).map((n) => n.bounds);
        const bad = [];
        if (ts.length !== 3) bad.push(`${ts.length} avisos en la pila (3)`);
        if (node(t, 'toast')) bad.push('un aviso suelto aparte de la pila');
        for (let i = 1; i < ts.length; i++) {
          if (!(ts[i].y >= ts[i - 1].y + ts[i - 1].h)) bad.push(`el aviso ${i} pisa al anterior`);
          if (Math.abs(ts[i].x + ts[i].w / 2 - (ts[0].x + ts[0].w / 2)) > 2) bad.push(`el aviso ${i} no está centrado`);
        }
        return bad.join(' · ');
      });
      await check('C693 nativo: Atajos como la web: «Sin atajo» es un botón con fondo y las teclas de las listas incluyen ratón y doble clic', async () => {
        await ensure('keys');
        const t = await native.tree();
        const bad = [];
        const key = t.nodes.find((n) => /^hk-.+-key$/.test(n.id));
        if (!key) bad.push('sin grabadores');
        for (const id of ['kl-list-1-what', 'kl-mini-1-what', 'kl-mini-2-what']) if (!node(t, id)) bad.push(`falta ${id}`);
        if (!/Elegir varios/.test(node(t, 'kl-list-1-what')?.label ?? '')) bad.push(`kl-list-1: ${node(t, 'kl-list-1-what')?.label}`);
        await native.invoke('set-nav-music');
        const t2 = await native.tree();
        const g = ['po-skip-5', 'po-skip-30'].map((id) => node(t2, id)?.bounds);
        if (g.some((b) => !b) || Math.abs(g[0].w - g[1].w) > 2 || Math.abs(g[0].y - g[1].y) > 1) bad.push('⏮ ⏭ no es una barra de partes iguales');
        return bad.join(' · ');
      });
      await check('C918 nativo: Fundido: la duración y el texto de abajo dicen lo mismo', async () => {
        await native.invoke('set-nav-music');
        const bad = [];
        const agree = async (where) => {
          const t = await native.tree();
          const sub = node(t, 'po-fade-sub')?.text ?? '';
          const hint = node(t, 'fade-hint')?.text ?? node(t, 'fade-hint')?.label ?? '';
          const secs = /^(\d+) s$/.exec(sub)?.[1];
          if (secs ? !hint.includes(`${secs} s`) || /^Sin fundido/.test(hint) : !/^Sin fundido/.test(hint)) bad.push(`${where}: «${sub}» con «${hint}»`);
          return secs;
        };
        const was = await agree('al abrir');
        await native.mouse('po-fade');
        await sleep(300);
        const now = await agree('después de moverlo');
        if (!now) bad.push('el clic en la barra no puso un fundido');
        // back to what it was
        await native.keys('home');
        for (let i = 0; i < Number(was || 0); i++) await native.keys('right');
        await sleep(200);
        await agree('al volverlo');
        return bad.join(' · ');
      });
      await check('C436 nativo: una copia de prueba sin BAKIN_LAN_TEST no comparte en la red y lo dice', async () => {
        await ensure('home');
        await native.invoke('lan-on');
        const err = await until(async () => node(await native.tree(), 'lan-error'));
        const bad = [];
        if (!err) bad.push('no dijo por qué no comparte');
        if (settingsFile()?.lan_enabled) bad.push('quedó lan_enabled prendido sin servir');
        return bad.join(' · ');
      });
      // ---- B3: the web smoke's Configuración checks with their numbers (QA C27, C37, C56, C79,
      // C80, C104, R32), natively
      await check('C27/C79 nativo: Configuración por categorías, cada ajuste una sola vez (nada en las barras laterales) y Consumo con el total real', async () => {
        const bad = [];
        await allCloseSettings();
        const outside = new Set((await native.tree()).nodes.map((n) => n.id));
        await ensure();
        const where = {};
        const want = { appearance: ['bg-tint', 'look-refract'], wallpapers: [], music: ['eq-on', 'ld-mode-track'], keys: ['hk-mini-key'], accounts: ['wh-key', 'cv-extension'], usage: ['usage-refresh'] };
        for (const s of ['general', 'appearance', 'wallpapers', 'music', 'keys', 'downloads', 'accounts', 'home', 'usage']) {
          await native.invoke(`set-nav-${s}`);
          // every control of the section, scrolled into view (the probe reaches what isn't drawn too)
          for (let i = 0; i < 20; i++) await native.mouse('settings-body', 'wheel', -600);
          // the dialog's own controls: what the window doesn't have without it
          const ids = (await native.tree()).nodes.filter((n) => n.interactive && !outside.has(n.id) && !/^set-nav-|^settings-/.test(n.id)).map((n) => n.id);
          for (const id of ids) (where[id] ??= new Set()).add(s);
          for (const id of want[s] ?? []) if (!ids.includes(id)) bad.push(`${s} no tiene ${id}`);
        }
        const dup = Object.entries(where).filter(([, s]) => s.size > 1).map(([id, s]) => `${id} (${[...s].join(', ')})`);
        if (dup.length) bad.push(`en más de una sección: ${dup.slice(0, 4).join(' · ')}`);
        // no copies in the sidebars (0.7.1): the settings' controls are nowhere else in the window
        const leaked = ['ui-lang', 'bg-tint', 'eq-on', 'look-refract', 'media-limit', 'wh-key', 'hk-mini-key', 'ld-mode-track'].filter((id) => outside.has(id));
        if (leaked.length) bad.push(`fuera de Configuración también: ${leaked.join(', ')}`);
        // Consumo: Bakin's real total (every process it started, like the Task Manager)
        await native.invoke('set-nav-usage');
        const total = await until(async () => { const v = Number(/(\d+)\s*MB/.exec((await text('usage-total')) ?? '')?.[1]); return v > 0 ? v : null; }, 8000);
        const real = (await native.metrics()).private_ws_mb;
        if (!total) bad.push(`Consumo no muestra un total: «${await text('usage-total')}»`);
        else if (real && (total < real * 0.5 || total > real * 2)) bad.push(`Consumo dice ${total} MB y Bakin usa ${real} MB`);
        await native.invoke('set-nav-general');
        return bad.join(' · ');
      });
      await check('C56 nativo: los diálogos grandes (Configuración, Presets, Herramientas) con vidrio liviano, nunca refracción', async () => {
        const bad = [];
        await ensure('appearance');
        const glass = (await cfg()).look?.glass;
        const drawn = async () => { await sleep(150); return (await native.state()).published?.panel; };
        let p = await drawn();
        if (p?.kind === 'dialog' && p.drawn === 'refract') bad.push(`Configuración con refracción (vidrio ${glass})`);
        for (const [btn, dlg] of [['btn-presets', 'preset-dialog'], ['btn-set-tools', 'tools']]) {
          await ensure('downloads');
          if (!node(await native.tree(), btn)) { bad.push(`sin ${btn}`); continue; }
          await native.invoke(btn);
          await until(async () => (await native.state()).dialogs.some((d) => d !== 'settings'), 3000);
          p = await drawn();
          if (p?.kind === 'dialog' && p.drawn === 'refract') bad.push(`${dlg} con refracción`);
          await allCloseSettings();
        }
        return bad.join(' · ');
      });
      await check('C80 nativo: un aviso con Configuración abierta se ve y se toca encima del diálogo', async () => {
        const bad = [];
        await ensure('general');
        await native.action('bakin::ProbeToasts');
        const t = await native.tree();
        const act = t.nodes.find((n) => /^music-toast-\d+-action$/.test(n.id));
        if (!act?.visible) return `sin el aviso con su acción a la vista: ${JSON.stringify(t.nodes.filter((n) => /toast/.test(n.id)).map((n) => n.id))}`;
        const dlg = node(t, 'settings')?.bounds;
        if (!dlg) bad.push('Configuración se cerró');
        // a real click where the toast's «Deshacer» is: it reaches the toast (over the dialog and
        // its dim), not the dialog
        const before = (await native.state()).published?.music?.toasts ?? [];
        await native.mouse(act.id, 'click');
        const gone = await until(async () => !((await native.state()).published?.music?.toasts ?? []).includes('Se borró la lista.'), 3000);
        if (!gone) bad.push(`el clic no llegó al aviso: ${JSON.stringify(before)}`);
        if (!(await native.state()).dialogs.includes('settings')) bad.push('el clic cerró Configuración (el aviso estaba debajo)');
        return bad.join(' · ');
      });
      await check('C37 nativo: el fondo se dibuja una vez y solo de nuevo al cambiar el tamaño, nunca por cuadro', async () => {
        const bad = [];
        await allCloseSettings();
        const builds = async () => { await ensure(); const b = (await cfg()).backdrop_builds; await allCloseSettings(); return b; };
        const b0 = await builds();
        await native.invoke('view-music');
        for (let i = 0; i < 20; i++) await native.mouse('lib-grid', 'wheel', i < 10 ? -360 : 360);
        await sleep(1200);
        const b1 = await builds();
        if (b1 !== b0) bad.push(`se volvió a dibujar sin cambiar nada: ${b0} → ${b1}`);
        await native.resize(1100, 720);
        await sleep(900);
        const b2 = await builds();
        if (!(b2 > b1)) bad.push(`un cambio de tamaño no lo redibujó: ${b1} → ${b2}`);
        await sleep(1200);
        const b3 = await builds();
        if (b3 !== b2) bad.push(`siguió dibujándose solo: ${b2} → ${b3}`);
        await native.resize(1280, 840);
        await sleep(600);
        return bad.join(' · ');
      });
      await check('R32 nativo: Configuración › Música › Ecualizador: las diez bandas dentro de su panel', async () => {
        const bad = [];
        for (const w of [1280, 980, 720]) {
          await native.resize(w, 820);
          await ensure('music');
          for (let i = 0; i < 20 && !node(await native.tree(), 'eq-band9')?.visible; i++) await native.mouse('settings-body', 'wheel', -300);
          const t = await native.tree();
          const box = (node(t, 'settings-body') ?? node(t, 'settings'))?.bounds;
          const bands = [...Array(10).keys()].map((i) => node(t, `eq-band${i}`)?.bounds);
          if (bands.some((b) => !b)) { bad.push(`${w}: faltan bandas`); continue; }
          const out = bands.map((b, i) => (b.x < box.x - 0.5 || b.x + b.w > box.x + box.w + 0.5 ? i : null)).filter((i) => i !== null);
          if (out.length) bad.push(`${w}: las bandas ${out.join(',')} salen del panel`);
        }
        await native.resize(1280, 840);
        await ensure('general');
        return bad.join(' · ');
      });
      await check('C1003 nativo: el puntero de Windows sobre las barras es la mano (nunca el de cambiar tamaño)', async () => {
        // the user, α1.0.0·8: «cuando paso el mouse por ciertas barras se ve como el ícono de
        // "resize" en vez del dedito apuntando». Each control is hovered through the probe and the
        // pointer read back from the window (hit test + WM_SETCURSOR), not from the registry.
        const bad = [];
        const want = async (id, kind) => {
          const n = node(await native.tree(), id);
          if (!n?.visible) { bad.push(`${id} no se ve`); return; }
          const c = await native.cursor(id);
          if (c.cursor !== kind) bad.push(`${id}: ${c.cursor} (hit ${c.hit}, registro ${c.registered}; tiene que ser ${kind})`);
        };
        await native.resize(1280, 820);
        // Configuración: the EQ's bands (standing bars) and the music section's sliders
        await ensure('music');
        for (let i = 0; i < 20 && !node(await native.tree(), 'eq-band9')?.visible; i++) await native.mouse('settings-body', 'wheel', -300);
        for (const id of ['eq-band0', 'eq-band9']) await want(id, 'PointingHand');
        for (let i = 0; i < 4; i++) await native.mouse('settings-body', 'wheel', 1200);
        for (let i = 0; i < 20 && !node(await native.tree(), 'po-fade')?.visible; i++) await native.mouse('settings-body', 'wheel', -300);
        if (node(await native.tree(), 'po-fade')?.enabled) await want('po-fade', 'PointingHand');
        // Apariencia › Personalizado: «Transparencia»
        await ensure('appearance');
        try {
          await native.invoke('look-preset-custom');
          await native.invoke('look-window-transparent');
          for (let i = 0; i < 20 && !node(await native.tree(), 'look-amount')?.visible; i++) await native.mouse('settings-body', 'wheel', -300);
          if (node(await native.tree(), 'look-amount')?.enabled) await want('look-amount', 'PointingHand'); else bad.push('look-amount deshabilitado');
        } finally {
          await native.invoke('look-preset-original');
        }
        // the window: a button, the search field, and the top edge, which really resizes the window
        // (Windows' arrows stay there); the player's bars are checked where music plays (C94's block)
        await native.keys('escape');
        if ((await dialogs()).includes('settings')) await native.keys('escape');
        await want('btn-settings', 'PointingHand');
        await want('lib-q', 'IBeam');
        const edge = await native.cursor({ x: 640, y: 1 });
        if (edge.cursor !== 'ResizeUpDown') bad.push(`borde de arriba: ${edge.cursor} (hit ${edge.hit}; tiene que ser ResizeUpDown)`);
        await native.resize(1280, 840);
        await ensure('general');
        return bad.join(' · ');
      });
      await check('C104/C1006 nativo: Idioma › English pasa la ventana, sus diálogos y la bandeja al inglés; Español la devuelve', async () => {
        const bad = [];
        await ensure('general');
        await native.invoke('ui-lang');
        await native.invoke('ui-lang-opt-en');
        const en = await until(async () => /Appearance/.test((await text('set-nav-appearance')) ?? '') ? 1 : null, 4000);
        if (!en) bad.push(`Configuración siguió en castellano: «${await text('set-nav-appearance')}»`);
        if (settingsFile()?.lang !== 'en') bad.push(`lang: ${settingsFile()?.lang}`);
        // C1006: the tray speaks it too, at once (it used to wait for the next start)
        const trayEn = (await native.state()).published?.tray;
        if (!trayEn?.english || trayEn.items?.[0]?.text !== 'Open Bakin' || trayEn.items?.at(-1)?.text !== 'Quit Bakin') bad.push(`la bandeja siguió en castellano: ${JSON.stringify(trayEn?.items?.map((i) => i.text))}`);
        await allCloseSettings();
        const shell = (await native.tree()).nodes.map((n) => `${n.label ?? ''} ${n.text ?? ''}`).join(' | ');
        if (!/Settings/.test(shell)) bad.push('la ventana no dice «Settings»');
        if (/Configuración/.test(shell)) bad.push('la ventana sigue diciendo «Configuración»');
        await ensure('general');
        await native.invoke('ui-lang');
        await native.invoke('ui-lang-opt-es');
        if (!(await until(async () => /Apariencia/.test((await text('set-nav-appearance')) ?? '') ? 1 : null, 4000))) bad.push('Español no la devolvió');
        if (settingsFile()?.lang !== 'es') bad.push(`lang al volver: ${settingsFile()?.lang}`);
        const trayEs = (await native.state()).published?.tray;
        if (trayEs?.english || trayEs?.items?.[0]?.text !== 'Abrir Bakin') bad.push(`la bandeja no volvió al castellano: ${JSON.stringify(trayEs?.items?.map((i) => i.text))}`);
        return bad.join(' · ');
      });
      // C1038 (the user, 2026-12-09: «barra de búsqueda tan chica como el texto de adentro»)
      await check('C1038 nativo: la búsqueda de arriba mide lo que dice (es/en, 1280/980/720), crece al enfocarla y no pisa nada', async () => {
        const bad = [];
        const bx = (t, id) => node(t, id)?.bounds;
        try {
          for (const [lang, said] of [['en', /Appearance/], ['es', /Apariencia/]]) {
            await ensure('general');
            await native.invoke('ui-lang');
            await native.invoke(`ui-lang-opt-${lang}`);
            await until(async () => said.test((await text('set-nav-appearance')) ?? '') ? 1 : null, 4000);
            await allCloseSettings();
            await native.invoke('view-music');
            for (const w of [1280, 980, 720]) {
              await native.resize(w, 820);
              // one frame measures the room, the next may say «Buscar»
              await sleep(300);
              const t = await native.tree();
              const s = (await native.state()).published?.search;
              const q = bx(t, 'lib-q'), dl = bx(t, 'btn-download'), tabs = bx(t, 'view');
              if (!q || !s) { bad.push(`${lang} ${w}: sin la búsqueda (${JSON.stringify(s)})`); continue; }
              if (!s.idle) bad.push(`${lang} ${w}: no quedó en reposo`);
              else if (q.w > 41 && Math.abs(q.w - s.natural) > 2) bad.push(`${lang} ${w}: mide ${Math.round(q.w)} px y lo que dice pide ${Math.round(s.natural)}`);
              if (q.w > 330) bad.push(`${lang} ${w}: ${Math.round(q.w)} px en reposo (más que su texto)`);
              if (dl && q.x + q.w > dl.x + 1) bad.push(`${lang} ${w}: pisa «Descargar»`);
              if (tabs && tabs.x + tabs.w > q.x + 1) bad.push(`${lang} ${w}: pisa las pestañas`);
              // (centred with «Descargar» where the sides leave room for it: C74, at 1920)
            }
            await native.resize(1280, 820);
            await sleep(200);
            const idleW = bx(await native.tree(), 'lib-q')?.w ?? 0;
            await native.invoke('lib-q');
            const grown = await until(async () => { const b = bx(await native.tree(), 'lib-q'); return b && b.w > idleW + 40 ? b.w : null; }, 3000);
            if (!grown) bad.push(`${lang}: enfocada no crece (${Math.round(idleW)} px)`);
            await native.keys('escape');
            await native.invoke('lib-title').catch(() => {});
            const back = await until(async () => { const b = bx(await native.tree(), 'lib-q'); return b && Math.abs(b.w - idleW) < 2 ? 1 : null; }, 3000);
            if (!back) bad.push(`${lang}: sin el foco no vuelve a su ancho (${Math.round(bx(await native.tree(), 'lib-q')?.w)} px, era ${Math.round(idleW)})`);
          }
        } finally {
          await native.resize(1280, 840);
        }
        return bad.join(' · ');
      });
      await check('nativo: sin pánicos ni errores (Configuración)', noProblems);
      await check('C176 nativo: Configuración no tomó el primer plano', neverForeground);
      await close();
    }

    // ---- «Copia de seguridad» and «En tu casa», native (PLAN-1.0 α7 P3, β; QA C420–C436): a data
    // folder of its own with playlists, plays and shortcuts; the zip in the work dir (the pickers
    // answer it: BAKIN_FAKE_BACKUP_*), the home server only on 127.0.0.1 (BAKIN_LAN_TEST=1) on a
    // port of the run, links from the «phone» into this binary's queue with the fake yt-dlp
    const bkHome = path.join(work, 'home-backup');
    const bkZip = path.join(work, 'respaldo', 'copia.zip');
    const lanPort = 47000 + Math.floor(Math.random() * 2000);
    const bkFile = (rel) => path.join(bkHome, ...rel.split('/'));
    const bkJson = (rel) => { try { return JSON.parse(fs.readFileSync(bkFile(rel), 'utf8')); } catch { return null; } };
    fs.mkdirSync(path.join(bkHome, 'music'), { recursive: true });
    fs.mkdirSync(path.dirname(bkZip), { recursive: true });
    // the phone's link downloads into the work dir, never the user's Downloads
    fs.mkdirSync(path.join(work, 'dl-backup'), { recursive: true });
    fs.writeFileSync(bkFile('ui-settings.json'), JSON.stringify({ out_dir: path.join(work, 'dl-backup'), lan_enabled: false, lan_port: lanPort, musicbrainz: true, lang: 'es' }));
    fs.writeFileSync(bkFile('hotkeys.json'), JSON.stringify({ next: 'Ctrl+Alt+N' }));
    fs.writeFileSync(bkFile('music/playlists.json'), JSON.stringify({ playlists: [{ id: 'pl1', name: 'Rock', kind: 'list', ids: ['md:Música|a.mp3'], created: 1000, updated: 1000 }] }));
    fs.writeFileSync(bkFile('music/plays.json'), JSON.stringify({ 'md:Música|a.mp3': { n: 3, last: 1000 } }));
    if (fakeYt && fs.existsSync(fakeYt)) {
      await open('backup', [], { BAKIN_QUEUE: 'rust', BAKIN_FAKE_YTDLP: fakeYt, BAKIN_LAN_TEST: '1', BAKIN_FAKE_BACKUP_DIR: bkZip, BAKIN_FAKE_BACKUP_ZIP: bkZip });
    }
    if (probe && probe.name === 'backup') {
      const cfg = async () => (await native.state()).published?.settings ?? {};
      const bk = async () => (await cfg()).backup ?? {};
      const dialogs = async () => (await native.state()).dialogs;
      const until = async (f, ms = 6000) => { for (let i = 0; i < ms / 100; i++) { const v = await f(); if (v) return v; await sleep(100); } return null; };
      const ensure = async (sec) => {
        if ((await dialogs()).includes('welcome')) await native.invoke('welcome-skip');
        if (!(await dialogs()).includes('settings')) await native.invoke('btn-settings');
        await native.invoke(`set-nav-${sec}`);
      };
      // a control further down the section: scrolled into sight first (to the top, then down)
      const tap = async (id) => {
        let n = node(await native.tree(), id);
        if (n && !n.visible) for (let i = 0; i < 4; i++) await native.mouse('settings-body', 'wheel', 1200);
        for (let i = 0; i < 16 && n && !n.visible; i++) {
          await native.mouse('settings-body', 'wheel', -300);
          n = node(await native.tree(), id);
        }
        return native.invoke(id);
      };
      const lan = async (q) => {
        try {
          const r = await fetch(`http://127.0.0.1:${lanPort}/rest/${q}${q.includes('?') ? '&' : '?'}f=json`);
          return (await r.json())['subsonic-response'];
        } catch (e) { return { refused: String(e.cause?.code || e.message) }; }
      };
      await native.resize(1280, 840);
      await check('C420 nativo: «Exportar…» guarda la copia donde se eligió y lo dice', async () => {
        await ensure('general');
        await tap('backup-export');
        const r = await until(async () => (await bk()).result);
        if (!r) return 'no terminó';
        if (r.error) return r.text;
        if (!fs.existsSync(bkZip) || fs.statSync(bkZip).size < 200) return 'no está el .zip';
        return /Copia guardada/.test(r.text) ? '' : `dijo «${r.text}»`;
      });
      await check('C421 nativo: «Importar…» muestra qué trae antes de cambiar nada y lo suma sin pisar', async () => {
        // meanwhile here: the shortcuts and the playlist lost, MusicBrainz no longer chosen
        fs.unlinkSync(bkFile('hotkeys.json'));
        fs.writeFileSync(bkFile('music/playlists.json'), JSON.stringify({ playlists: [] }));
        const ui = bkJson('ui-settings.json');
        delete ui.musicbrainz;
        fs.writeFileSync(bkFile('ui-settings.json'), JSON.stringify(ui));
        await tap('backup-import');
        const p = await until(async () => (await bk()).preview);
        if (!p) return `sin vista previa: ${JSON.stringify((await bk()).result)}`;
        const bad = [];
        if (!(p.info.lines || []).some((l) => /playlist/.test(l))) bad.push(`líneas ${JSON.stringify(p.info.lines)}`);
        if (fs.existsSync(bkFile('hotkeys.json'))) bad.push('cambió algo antes de «Importar»');
        if (!node(await native.tree(), 'backup-import-go')) bad.push('sin «Importar»');
        await tap('backup-import-go');
        const r = await until(async () => (await bk()).result);
        if (!r || r.error) return `importar: ${JSON.stringify(r)}`;
        if (bkJson('hotkeys.json')?.next !== 'Ctrl+Alt+N') bad.push('los atajos no volvieron');
        if (!(bkJson('music/playlists.json')?.playlists || []).some((x) => x.name === 'Rock')) bad.push('la playlist no volvió');
        if ('musicbrainz' in (bkJson('ui-settings.json') || {})) bad.push('prendió MusicBrainz desde la copia');
        if (!fs.readdirSync(bkFile('backups')).some((f) => f.startsWith('before-import-'))) bad.push('sin copia de seguridad previa');
        if (!node(await native.tree(), 'backup-undo')) bad.push('sin «Deshacer»');
        return bad.join(' · ');
      });
      await check('C422 nativo: la misma copia otra vez avisa que ya se importó', async () => {
        await tap('backup-import');
        const p = await until(async () => (await bk()).preview);
        if (!p) return 'sin vista previa';
        await tap('backup-import-cancel');
        const w = (p.info.warnings || []).join(' ');
        return /Ya importaste/.test(w) && p.info.already_imported ? '' : `avisos: ${w}`;
      });
      await check('C424 nativo: «Deshacer» pregunta si algo cambió después y deja todo como antes', async () => {
        const bad = [];
        // a play after the import: undoing asks first
        fs.writeFileSync(bkFile('music/plays.json'), JSON.stringify({ 'md:Música|a.mp3': { n: 99, last: 2000 } }));
        await tap('backup-undo');
        const ask = await until(async () => (await bk()).undo_ask);
        if (!ask) bad.push('no preguntó');
        else if (!ask.includes('plays.json')) bad.push(`nombró ${ask}`);
        if (ask) await tap('backup-undo-go');
        const done = await until(async () => { const b = await bk(); return !b.last && b.result && !b.undo_ask ? b : null; });
        if (!done) return `no terminó: ${JSON.stringify(await bk())}`;
        if (fs.existsSync(bkFile('hotkeys.json'))) bad.push('los atajos que trajo siguen');
        if ((bkJson('music/playlists.json')?.playlists || []).length) bad.push('la playlist que trajo sigue');
        if (node(await native.tree(), 'backup-undo')) bad.push('«Deshacer» sigue a la vista');
        return bad.join(' · ');
      });
      await check('C430 nativo: «En tu casa» solo escucha al prenderlo, en 127.0.0.1, con el QR y el código', async () => {
        const before = await lan('ping');
        if (!before.refused) return 'escuchaba antes de prenderlo';
        await ensure('home');
        await native.invoke('lan-on');
        const h = await until(async () => (await bk()).home?.running && (await bk()).home);
        if (!h) return `no arrancó: ${JSON.stringify((await bk()).home)}`;
        const bad = [];
        if (!h.addresses.every((a) => a.startsWith('127.0.0.1:'))) bad.push(`escucha en ${h.addresses}`);
        if (h.url !== `http://127.0.0.1:${lanPort}`) bad.push(`url ${h.url}`);
        if (!/^[A-HJ-KM-NP-Z2-9]{4}-[A-HJ-KM-NP-Z2-9]{4}-[A-HJ-KM-NP-Z2-9]{4}$/.test(h.code)) bad.push(`código ${h.code}`);
        if (!node(await native.tree(), 'lan-pair')) bad.push('sin el QR');
        if (bkJson('ui-settings.json')?.lan_enabled !== true) bad.push('no guardó lan_enabled');
        const ok = await lan(`ping?u=bakin&p=${encodeURIComponent(h.code)}`);
        if (ok.status !== 'ok') bad.push(`ping con el código ${h.code}: ${JSON.stringify(ok)} (estado ${JSON.stringify(h)})`);
        return bad.join(' · ');
      });
      await check('C433 nativo: un enlace del celular va a la cola nativa y la PC lo avisa', async () => {
        const h = (await bk()).home;
        const r = await lan(`bakinLink?u=bakin&p=${encodeURIComponent(h.code)}&url=${encodeURIComponent('https://www.youtube.com/watch?v=smokeLAN')}`);
        if (r.status !== 'ok') return `bakinLink: ${JSON.stringify(r)}`;
        const f = path.join(bkHome, 'notifications.jsonl');
        const seen = await until(async () => fs.existsSync(f) && /un enlace desde el tel/.test(fs.readFileSync(f, 'utf8')));
        const bad = [];
        if (!seen) bad.push('la PC no avisó');
        const bogus = await lan(`bakinLink?u=bakin&p=${encodeURIComponent(h.code)}&url=${encodeURIComponent('javascript:alert(1)')}`);
        if (bogus.status === 'ok') bad.push('aceptó algo que no es un enlace');
        // the fake yt-dlp's file lands in the copy's own download folder (never the user's)
        const landed = await until(async () => {
          const d = path.join(work, 'dl-backup', 'Música');
          return fs.existsSync(d) && fs.readdirSync(d).some((x) => x.includes('smokeLAN'));
        }, 20000);
        if (!landed) bad.push('la descarga no llegó a la carpeta de la copia');
        return bad.join(' · ');
      });
      // C584/C585 (β B5): a page that rebinds its own name to this PC is refused; a phone link to
      // this PC itself (loopback, link-local) never reaches the queue
      await check('C584 nativo: «En tu casa» contesta solo por la dirección (un Host ajeno: 403)', async () => {
        const h = (await bk()).home;
        const get = (host) => new Promise((resolve) => {
          const req = http.request({ host: '127.0.0.1', port: lanPort, path: `/rest/ping?u=bakin&p=${encodeURIComponent(h.code)}&f=json`, headers: { Host: host } }, (res) => { res.resume(); resolve(res.statusCode); });
          req.on('error', (e) => resolve(String(e.code || e.message)));
          req.end();
        });
        const bad = [];
        const evil = await get('rebind.example');
        if (evil !== 403) bad.push(`Host ajeno: ${evil}`);
        const ok = await get(`127.0.0.1:${lanPort}`);
        if (ok !== 200) bad.push(`Host 127.0.0.1: ${ok}`);
        return bad.join(' · ');
      });
      await check('C585 nativo: un enlace del celular a esta misma PC no entra', async () => {
        const h = (await bk()).home;
        const bad = [];
        for (const u of ['http://127.0.0.1:8080/a.mp3', 'http://169.254.169.254/latest', 'http://localhost/a']) {
          const r = await lan(`bakinLink?u=bakin&p=${encodeURIComponent(h.code)}&url=${encodeURIComponent(u)}`);
          if (r.status === 'ok') bad.push(`aceptó ${u}`);
        }
        return bad.join(' · ');
      });
      await check('C100/C101 nativo: «En tu casa» como Subsonic (biblioteca, búsqueda, álbumes) y la página del celular en /app/', async () => {
        const h = (await bk()).home;
        const a = `u=bakin&p=${encodeURIComponent(h.code)}`;
        const bad = [];
        const page = await fetch(`http://127.0.0.1:${lanPort}/app/`).then(async (r) => ({ status: r.status, type: r.headers.get('content-type'), body: await r.text() })).catch((e) => ({ status: String(e) }));
        if (page.status !== 200 || !/text\/html/.test(page.type ?? '') || !/\/rest\//.test(page.body ?? '')) bad.push(`la página del celular: ${page.status} ${page.type}`);
        const root = await fetch(`http://127.0.0.1:${lanPort}/`, { redirect: 'manual' }).then((r) => [r.status, r.headers.get('location')]).catch((e) => [String(e)]);
        if (root[0] !== 302 || root[1] !== '/app/') bad.push(`/ no lleva a /app/: ${JSON.stringify(root)}`);
        for (const q of ['getLicense', 'getMusicFolders', 'search3?query=%22%22', 'getAlbumList2?type=newest&size=5', 'getPlaylists', 'getStarred2']) {
          const r = await lan(`${q}${q.includes('?') ? '&' : '?'}${a}`);
          if (r?.status !== 'ok') bad.push(`${q.split('?')[0]}: ${JSON.stringify(r).slice(0, 100)}`);
        }
        return bad.join(' · ');
      });
      // C480–C484: with no download folder chosen, a test copy downloads inside its BAKIN_HOME
      // (Descargas), never in the user's Downloads (a smoke made Música in the user's own Downloads);
      // ui-smoke.ps1's guard checks the user's folders didn't change
      await check('C483 nativo: sin carpeta elegida, la copia de prueba baja dentro de su BAKIN_HOME', async () => {
        const h = (await bk()).home;
        const s = bkJson('ui-settings.json') || {};
        const keep = s.out_dir;
        delete s.out_dir;
        fs.writeFileSync(bkFile('ui-settings.json'), JSON.stringify(s));
        try {
          const r = await lan(`bakinLink?u=bakin&p=${encodeURIComponent(h.code)}&url=${encodeURIComponent('https://www.youtube.com/watch?v=smokeHOME')}`);
          if (r.status !== 'ok') return `bakinLink: ${JSON.stringify(r)}`;
          const d = path.join(bkHome, 'Descargas', 'Música');
          const landed = await until(async () => fs.existsSync(d) && fs.readdirSync(d).some((x) => x.includes('smokeHOME')), 20000);
          return landed ? '' : `la descarga no llegó a ${d}`;
        } finally {
          fs.writeFileSync(bkFile('ui-settings.json'), JSON.stringify({ ...(bkJson('ui-settings.json') || {}), out_dir: keep }));
        }
      });
      await check('C432 nativo: un código equivocado no entra, y diez seguidos frenan un minuto', async () => {
        const h = (await bk()).home;
        const bad = [];
        const wrong = await lan('ping?u=bakin&p=AAAA-BBBB-CCCC');
        if (wrong.error?.code !== 40) bad.push(`código malo: ${JSON.stringify(wrong)}`);
        for (let i = 0; i < 10; i++) await lan('ping?u=bakin&p=AAAA-BBBB-CCCC');
        const held = await lan(`ping?u=bakin&p=${encodeURIComponent(h.code)}`);
        if (held.error?.code !== 40) bad.push('después de 10 fallidos el bueno entró enseguida');
        return bad.join(' · ');
      });
      await check('C431 nativo: «Cambiar el código» pregunta y desconecta al código viejo', async () => {
        const old = (await bk()).home.code;
        await tap('lan-pair-new-code');
        if (!(await until(async () => (await bk()).code_ask))) return 'no preguntó';
        await tap('lan-code-go');
        const h = await until(async () => { const x = (await bk()).home; return x?.running && x.code !== old ? x : null; });
        if (!h) return `no cambió: ${JSON.stringify((await bk()).home)}`;
        if (h.error) return `error: ${h.error}`;
        const bad = [];
        if ((await lan(`ping?u=bakin&p=${encodeURIComponent(old)}`)).status === 'ok') bad.push('el código viejo sigue entrando');
        if ((await lan(`ping?u=bakin&p=${encodeURIComponent(h.code)}`)).status !== 'ok') bad.push('el código nuevo no entra');
        return bad.join(' · ');
      });
      await check('C430 nativo: apagado, el puerto se cierra', async () => {
        await native.invoke('lan-on');
        if (!(await until(async () => (await bk()).home && !(await bk()).home.running))) return 'no se apagó';
        const r = await lan('ping');
        const bad = [];
        if (!r.refused) bad.push('sigue escuchando');
        if (bkJson('ui-settings.json')?.lan_enabled !== false) bad.push('lan_enabled no quedó apagado');
        return bad.join(' · ');
      });
      await check('nativo: sin pánicos ni errores (copia de seguridad y En tu casa)', noProblems);
      await check('C176 nativo: copia de seguridad y En tu casa no tomaron el primer plano', neverForeground);
      await close();
    }

    // PNGs from the probe (8-bit RGBA or RGB, not interlaced), for the goldens (TEST §3.3)
    const zlib = await import('node:zlib');
    const decodePng = (buf) => {
      let pos = 8, w = 0, h = 0, ct = 6;
      const idat = [];
      while (pos < buf.length) {
        const len = buf.readUInt32BE(pos), type = buf.toString('latin1', pos + 4, pos + 8), data = buf.subarray(pos + 8, pos + 8 + len);
        if (type === 'IHDR') { w = data.readUInt32BE(0); h = data.readUInt32BE(4); ct = data[9]; }
        if (type === 'IDAT') idat.push(data);
        pos += 12 + len;
      }
      const bpp = ct === 6 ? 4 : 3, stride = w * bpp, raw = zlib.inflateSync(Buffer.concat(idat)), out = Buffer.alloc(w * h * 4);
      let prev = Buffer.alloc(stride);
      for (let y = 0; y < h; y++) {
        const f = raw[y * (stride + 1)], line = Buffer.from(raw.subarray(y * (stride + 1) + 1, (y + 1) * (stride + 1)));
        for (let x = 0; x < stride; x++) {
          const a = x >= bpp ? line[x - bpp] : 0, b = prev[x], c = x >= bpp ? prev[x - bpp] : 0;
          const p = a + b - c, pa = Math.abs(p - a), pb = Math.abs(p - b), pc = Math.abs(p - c);
          line[x] = (line[x] + [0, a, b, (a + b) >> 1, pa <= pb && pa <= pc ? a : pb <= pc ? b : c][f]) & 255;
        }
        for (let x = 0; x < w; x++) for (let k = 0; k < 4; k++) out[(y * w + x) * 4 + k] = k < 3 ? line[x * bpp + k] : (bpp === 4 ? line[x * bpp + 3] : 255);
        prev = line;
      }
      return { w, h, px: out };
    };
    // ---- QA C960–C962 (the user, α·6: «los botones en las configuraciones le doy click y se apaga
    // instantáneo… a veces queda activo»): every switch of Configuración, clicked on and off over
    // the probe's real click path (press and release dispatched in the window), quick and slow (the
    // press held while the window draws: the user's), on the switch and on its row's text. After
    // each click the drawn state and the saved file follow, and they still do a second later.
    // the real app (an empty library): the real downloads host saves the hours, the real player
    // the equalizer; «En tu casa» on 127.0.0.1
    await open('toggles', [], { BAKIN_SAMPLE: '0', BAKIN_QUEUE: 'rust', ...(fakeYt ? { BAKIN_FAKE_YTDLP: fakeYt } : {}), BAKIN_LAN_TEST: '1' });
    if (probe && probe.name === 'toggles') {
      const tHome = path.join(work, 'home-toggles');
      // every saved JSON of the copy as leaf paths (file › key › …), the probe's own and the logs aside
      const saved = () => {
        const out = new Map();
        const walk = (dir, rel) => {
          for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
            const p = path.join(dir, e.name), r = rel ? `${rel}/${e.name}` : e.name;
            if (e.isDirectory()) { if (!['logs', 'cache', 'thumbs', 'covers'].includes(e.name)) walk(p, r); continue; }
            if (!e.name.endsWith('.json') || ['probe.json', 'measure.json'].includes(e.name) || fs.statSync(p).size > 2e6) continue;
            let v; try { v = JSON.parse(fs.readFileSync(p, 'utf8')); } catch { continue; }
            const flat = (x, k) => {
              if (x && typeof x === 'object' && !Array.isArray(x)) { for (const [a, b] of Object.entries(x)) flat(b, `${k}›${a}`); } else out.set(k, JSON.stringify(x));
            };
            flat(v, r);
          }
        };
        walk(tHome, '');
        return out;
      };
      const sameAt = (a, b, keys) => keys.every((k) => a.get(k) === b.get(k));
      // the file says `ref` at `keys` (most write within 400 ms; the player 2 s after a change)
      const changedFrom = async (ref) => { let now = saved(); for (let i = 0; i < 30 && [...new Set([...now.keys(), ...ref.keys()])].every((k) => now.get(k) === ref.get(k)); i++) { await sleep(100); now = saved(); } return now; };
      const fileIs = async (ref, keys) => { for (let i = 0; i < 30; i++) { if (sameAt(saved(), ref, keys)) return true; await sleep(100); } return false; };
      const drawn = async (id) => node(await native.tree(), id)?.checked;
      // the drawn state reaches `want` (at once for most; a switch that waits for its answer, like
      // the download hours or «En tu casa», within 3 s)
      const settle = async (id, want) => { for (let i = 0; i < 30; i++) { if ((await drawn(id)) === want) return true; await sleep(100); } return false; };
      // quick: press and release at once; slow: held 250 ms while frames are drawn
      const press = (id, slow) => call('POST', '/invoke', { id, hold: slow ? 250 : 0 });
      const waitSettings = async (id, ms = 6000) => { for (let t = 0; t < ms; t += 200) { if (node(await native.tree(), id)) return true; await sleep(200); } return false; };
      // C965 (the user, α·6): the top bar's mark is their own «B» (assets/brand/icons/mark), drawn
      // 1:1 at the window's scaling — the very pixels of the PNG for it, not the old stroke «B»
      await check('C965 nativo: la marca de arriba es la «B» del ícono del usuario, nítida (1:1 a la escala de la ventana)', async () => {
        const t = await native.tree();
        const n = node(t, 'brand-mark');
        if (!n) return 'no hay marca (brand-mark)';
        const scale = t.window.scale;
        if (Math.abs(n.bounds.w - 24) > 0.5 || Math.abs(n.bounds.h - 24) > 0.5) return `mide ${n.bounds.w}×${n.bounds.h}, no 24×24`;
        const sizes = [24, 30, 36, 42, 48, 60, 72];
        const want = Math.round(24 * scale);
        const px = sizes.find((s) => s >= want) ?? 72;
        const ref = decodePng(fs.readFileSync(new URL(`../assets/brand/icons/mark/${px}.png`, import.meta.url)));
        const s = await native.screenshot('brand-mark');
        fs.writeFileSync(path.join(work, `brand-mark-${Math.round(scale * 100)}.png`), s.png);
        const got = decodePng(s.png);
        if (got.w !== want || got.h !== want) return `captura ${got.w}×${got.h}, esperaba ${want}×${want} (escala ${scale})`;
        if (px !== want) return `sin marca para ${Math.round(scale * 100)} % (${want} px)`;
        let diff = 0, count = 0;
        for (let i = 0; i < ref.w * ref.h; i++) {
          if (ref.px[i * 4 + 3] !== 255) continue;  // the plate's round corners show what's behind
          for (let k = 0; k < 3; k++) diff += Math.abs(ref.px[i * 4 + k] - got.px[i * 4 + k]);
          count += 3;
        }
        const mean = diff / count;
        console.log(`     marca a ${Math.round(scale * 100)} %: ${px} px, diferencia media ${mean.toFixed(1)}`);
        return mean > 10 ? `no es la «B» del ícono tal cual (diferencia media ${mean.toFixed(1)} a ${Math.round(scale * 100)} %)` : '';
      });
      await native.resize(1100, 1000);
      await native.invoke('btn-settings');
      const sections =(await waitSettings('set-nav-general')) ? (await native.tree()).nodes.filter((n) => /^set-nav-/.test(n.id)).map((n) => n.id) : [];
      const baseDialogs = (await native.state()).dialogs.length;
      const tried = [];
      const later = [];
      await check('C960 nativo: cada interruptor de Configuración cambia una vez por clic y queda (rápido y lento, en el interruptor y en su fila)', async () => {
        if (!sections.length) return 'Configuración no abrió';
        const bad = [];
        for (const sec of sections) {
          await native.invoke(sec);
          await sleep(300);
          // «Refractar el escritorio» captures the screen: never in a test (and Apariencia is its own area)
          const ids = (await native.tree()).nodes.filter((n) => n.role === 'toggle' && n.enabled && n.id !== 'look-refract').map((n) => n.id);
          for (const id of ids) {
            const v0 = await drawn(id);
            if (typeof v0 !== 'boolean') { bad.push(`${id}: no dice si está prendido`); continue; }
            tried.push(id);
            const s0 = saved();
            // 1: quick, on the switch
            await press(id, false);
            if (!(await settle(id, !v0))) { bad.push(`${id}: el clic rápido no lo cambió`); await sleep(700); continue; }
            await sleep(700);
            if ((await drawn(id)) !== !v0) { bad.push(`${id}: volvió solo después del clic rápido`); continue; }
            const s1 = await changedFrom(s0);
            if ((await native.state()).dialogs.length > baseDialogs) { bad.push(`${id}: abrió un diálogo`); await native.keys('escape'); continue; }
            // 2: slow, on the switch (the user's): back to v0, and the file back with it
            await press(id, true);
            if (!(await settle(id, v0))) bad.push(`${id}: el clic lento no lo cambió (se volvió a apagar solo)`);
            await sleep(700);
            if ((await drawn(id)) !== v0) bad.push(`${id}: volvió solo después del clic lento`);
            const s2 = await changedFrom(s1);
            // what the click wrote: changed by the first click and changed back by the second (a
            // value written for the first time stays, with the «off» value: s2 is that state)
            const keys = [...s1.keys()].filter((k) => s0.get(k) !== s1.get(k) && s2.get(k) !== s1.get(k));
            if (!keys.length) {
              // the player keeps its own (the equalizer): saved when Bakin quits, checked below
              if (![...s1.keys()].some((k) => s0.get(k) !== s1.get(k))) { later.push({ id, v0 }); continue; }
              bad.push(`${id}: el archivo no volvió con el segundo clic`);
              continue;
            }
            // 3–5: slow on the row's text, quick on the row, quick on the switch, without waiting
            // on its row's text too, when it has a row (the equalizer's switch stands alone)
            const row = node(await native.tree(), `${id}-row`) ? `${id}-row` : id;
            for (const [target, slow] of [[row, true], [row, false], [id, false]]) {
              const want = !(await drawn(id));
              await press(target, slow);
              await settle(id, want);
            }
            if ((await drawn(id)) !== !v0) bad.push(`${id}: tres clics seguidos no lo dejaron cambiado`);
            await sleep(1000);
            if ((await drawn(id)) !== !v0) bad.push(`${id}: después de tres clics volvió solo`);
            if (!(await fileIs(s1, keys))) bad.push(`${id}: el archivo no quedó como se ve (${keys[0]})`);
            // 6: slow on the switch, as it started
            await press(id, true);
            await settle(id, v0);
            await sleep(1000);
            if ((await drawn(id)) !== v0) bad.push(`${id}: no volvió a como estaba`);
            if (!(await fileIs(s2, keys))) bad.push(`${id}: el archivo no volvió (${keys[0]})`);
          }
          // the ones saved only when Bakin quits: one more click each, quit, and the file says so
          for (const l of later.filter((x) => !x.sec)) {
            l.sec = sec;
            await press(l.id, true);
            await sleep(700);
            if ((await drawn(l.id)) !== !l.v0) bad.push(`${l.id}: el último clic no quedó`);
            // closed and opened again, Configuración still shows it as the user left it
            await native.keys('escape');
            await sleep(300);
            await native.invoke('btn-settings');
            await waitSettings(sec);
            await native.invoke(sec);
            await sleep(300);
            if ((await drawn(l.id)) !== !l.v0) bad.push(`${l.id}: al volver a abrir Configuración volvió a como estaba`);
          }
        }
        if (tried.length < 12) bad.push(`solo ${tried.length} interruptores (${tried.join(', ')})`);
        if (later.length) {
          const before = saved();
          await sleep(3000);  // the player writes its file 2 s after a change
          await close();
          const after = saved();
          const moved = [...after.keys()].filter((k) => before.get(k) !== after.get(k));
          for (const l of later) {
            if (!moved.some((k) => after.get(k) === String(!l.v0))) bad.push(`${l.id}: al salir no se guardó (${moved.slice(0, 4).join(', ')})`);
          }
        }
        return [...new Set(bad)].slice(0, 8).join(' · ');
      });
      console.log(`     interruptores probados: ${tried.join(', ')}${later.length ? ` (guardados al salir: ${later.map((l) => l.id).join(', ')})` : ''}`);
      if (probe) {
        await check('nativo: sin pánicos ni errores (los interruptores)', noProblems);
        await check('C176 nativo: los interruptores no tomaron el primer plano', neverForeground);
        await close();
      }
    }

    // ---- QA C1015 (the user, α1.0.0·10: «cambio de canción y cambia el color pero también se pone
    // transparente la ventana»): Cristal and «Con el color de la portada», animations on (the fade
    // is what broke it); a new song's colour, then another look, sampled while the background fades
    {
      const lookHome = path.join(work, 'home-look');
      fs.mkdirSync(lookHome, { recursive: true });
      fs.writeFileSync(path.join(lookHome, 'ui-state.json'), JSON.stringify({ values: { 'bg.tint': 'on', 'look.preset': 'cristal' } }));
      await open('look', [], { BAKIN_ANIM: '1' });
    }
    if (probe && probe.name === 'look') {
      const until = async (f, ms = 6000) => { for (let i = 0; i < ms / 50; i++) { const v = await f(); if (v) return v; await sleep(50); } return null; };
      const ground = async () => (await native.state()).published?.window_ground ?? {};
      // the painted ground's mean brightness (a test window's capture; PrintWindow shows Bakin's
      // own pixels, never the desktop): with the old background drawn whole it jumped ~30 %
      const mean = async () => {
        const { w, h, px } = decodePng((await native.screenshot()).png);
        let s = 0, n = 0;
        for (let y = 0; y < h; y += 9) for (let x = 0; x < w; x += 9) { const i = (y * w + x) * 4; s += px[i] + px[i + 1] + px[i + 2]; n += 3; }
        return s / n;
      };
      await native.resize(1280, 840);
      // the background rebuilt at the new size first (a resize never fades: C1015 needs the fades)
      await sleep(1200);
      if ((await native.state()).dialogs.includes('welcome')) await native.invoke('welcome-skip').catch(() => {});
      await check('C1015 nativo: con Cristal, cambiar de tema (el color de la portada) o de aspecto nunca vuelve la ventana opaca un rato: el fondo cubre lo del aspecto durante todo el fundido', async () => {
        const bad = [];
        const w0 = (await native.state()).published?.window_look;
        if (w0?.preset !== 'cristal' || Math.abs((w0?.fill ?? 0) - 0.25) > 0.01) return `no empezó en Cristal: ${JSON.stringify(w0)}`;
        await native.invoke('mv-songs');
        const rows = (await native.tree()).nodes.filter((n) => /^row-s\d+$/.test(n.id));
        if (rows.length < 8) return `sin temas (${rows.length})`;
        // a song plays and the ground takes its colour (the first fade), then settles
        await native.mouse(rows[0].id, 'double');
        if (!(await until(async () => { const g = await ground(); return g.fades >= 1 && !g.fading; }))) return `el fondo no tomó el color: ${JSON.stringify(await ground())}`;
        await sleep(300);
        const settled = await mean();
        // another song with another colour, the ground's brightness sampled while it fades
        const fades = (await ground()).fades;
        let during = [];
        for (const r of [rows[3], rows[6], rows[1]]) {
          await native.mouse(r.id, 'double');
          for (let k = 0; k < 6; k++) {
            const g = await ground();
            if (g.fading) during.push(await mean());
            await sleep(80);
          }
          await until(async () => !(await ground()).fading, 3000);
        }
        const g1 = await ground();
        if (!(g1.fades > fades)) bad.push(`ningún tema cambió el color (${fades} → ${g1.fades} fundidos)`);
        if (!(g1.max_dev < 0.01)) bad.push(`durante un fundido el fondo cubrió ${(g1.max_dev * 100).toFixed(0)} puntos más o menos que el aspecto (${g1.fill})`);
        const worst = during.reduce((m, v) => Math.max(m, Math.abs(v - settled)), 0);
        if (during.length && worst > 3) bad.push(`la captura cambió ${worst.toFixed(1)} de brillo durante el fundido (de ${settled.toFixed(1)}): la ventana se volvió opaca`);
        // a look change fades too: Cristal → Transparente, the window never opaque on the way
        const f2 = g1.fades;
        await native.invoke('btn-settings');
        await native.invoke('set-nav-appearance');
        await native.invoke('look-preset-transparente');
        if (!(await until(async () => (await ground()).fades > f2, 3000))) bad.push('cambiar de aspecto no hizo un fundido');
        await until(async () => !(await ground()).fading, 3000);
        const g2 = await ground();
        if (!(g2.max_dev < 0.01) || Math.abs(g2.fill - 0.2) > 0.01) bad.push(`al pasar a Transparente: ${JSON.stringify(g2)}`);
        await native.invoke('look-preset-original');
        await native.keys('escape');
        return bad.join(' · ');
      });
      await check('nativo: sin pánicos ni errores (aspecto y fundidos)', noProblems);
      await close();
    }

    // ---- Development Performance Telemetry (QA C907, C908): off by default (the main window's copy
    // wrote nothing); on in a test copy (BAKIN_TELEMETRY=1) it writes logs/perf.jsonl with the
    // screens opened, names and numbers only
    await open('telemetry', [], { BAKIN_TELEMETRY: '1' });
    if (probe && probe.name === 'telemetry') {
      await check('C904/C907/C908 nativo: telemetría apagada no escribe; prendida, perf.jsonl con pantallas y nada personal', async () => {
        const bad = [];
        if (!process.env.BAKIN_TELEMETRY && fs.existsSync(path.join(work, 'home-main', 'logs', 'perf.jsonl'))) bad.push('apagada (por defecto) igual escribió perf.jsonl');
        await native.invoke('view-photos');
        await sleep(400);
        await native.invoke('view-music');
        await sleep(400);
        await native.invoke('btn-settings');
        await native.invoke('set-nav-general');
        await sleep(400);
        // C904: the switch in Configuración › General › Desarrollo
        const sw = node(await native.tree(), 'dev-telemetry');
        if (!sw) bad.push('Configuración › General no tiene «Telemetría de rendimiento (desarrollo)»');
        await close();  // quitting writes what's left
        const file = path.join(work, 'home-telemetry', 'logs', 'perf.jsonl');
        if (!fs.existsSync(file)) return [...bad, 'no se escribió logs/perf.jsonl'].join(' · ');
        const recs = fs.readFileSync(file, 'utf8').split('\n').filter(Boolean).map((l) => JSON.parse(l));
        const screens = new Set(recs.filter((r) => r.k === 'screen').map((r) => r.n));
        for (const want of ['music.songs', 'photos.all']) if (!screens.has(want)) bad.push(`sin la pantalla ${want} (${[...screens].join(', ')})`);
        if (![...screens].some((n) => n.startsWith('settings.'))) bad.push('sin Configuración');
        if (!recs.some((r) => r.k === 'startup' && r.n === 'first_render')) bad.push('sin el arranque');
        if (!recs.some((r) => r.k === 'frames' && r.n === 'main')) bad.push('sin cuadros de la ventana');
        const name = /^[a-z][a-z0-9_]*(\.[a-z0-9_]+)*$/;
        for (const r of recs) {
          for (const [k, v] of Object.entries(r)) {
            if (!name.test(k)) bad.push(`clave rara ${k}`);
            else if (k === 'k' || k === 'n') { if (!name.test(v)) bad.push(`nombre raro ${v}`); }
            else if (typeof v !== 'number' && v !== null) bad.push(`${k} no es un número: ${JSON.stringify(v)}`);
          }
        }
        return [...new Set(bad)].slice(0, 6).join(' · ');
      });
      if (probe) await close();
    }
    // ---- C1044 (the user, 2026-12-09: «Telemetría OFF, ES OFF»): on, then off with the switch in
    // the middle of a session; from then on the writer thread is gone, nothing goes through the
    // switch and logs/perf.jsonl doesn't change while the copy keeps being used
    await open('telemetry-off', [], { BAKIN_TELEMETRY: '1' });
    if (probe && probe.name === 'telemetry-off') {
      await check('C1044 nativo: telemetría prendida y apagada a mitad de sesión: el hilo se va, nada pasa la llave y perf.jsonl no cambia', async () => {
        const bad = [];
        const perf = async () => (await call('GET', '/leaks?only=perf')).perf;
        const use = async () => {
          for (const v of ['view-photos', 'view-music']) { await native.invoke(v).catch(() => {}); await sleep(300); }
          await native.invoke('mv-songs').catch(() => {});
          for (let i = 0; i < 6; i++) await native.mouse('lib-grid', 'wheel', i % 2 ? 1200 : -1200).catch(() => {});
          await native.mouse('player-next', 'right').catch(() => {});
          await native.resize(1180, 760); await sleep(500); await native.resize(1100, 720);
        };
        await native.invoke('mv-songs').catch(() => {});
        await native.invoke('mus-play').catch(() => {});
        await use();
        let p = await perf();
        if (!p.enabled || !p.writer_running || !(p.passed > 0)) bad.push(`prendida no mide: ${JSON.stringify(p)}`);
        // off with the switch, as the user does
        await native.invoke('btn-settings');
        await native.invoke('set-nav-general');
        const sw = node(await native.tree(), 'dev-telemetry');
        if (!sw) return 'Configuración › General no tiene el interruptor';
        if (sw.checked !== true) bad.push(`el interruptor dice ${sw.checked} con la telemetría prendida`);
        await native.invoke('dev-telemetry');
        await native.keys('escape');
        let gone = false;
        for (let i = 0; i < 40 && !gone; i++) { p = await perf(); gone = !p.writer_running; if (!gone) await sleep(100); }
        if (p.enabled) bad.push('el interruptor no la apagó');
        if (!gone) bad.push('el hilo bakin-perf sigue vivo 4 s después de apagarla');
        const at = await perf();
        if (at.file_bytes === null || at.file_bytes === undefined) bad.push('prendida no escribió logs/perf.jsonl');
        // keep using the copy for a while (> the writer's 2 s flush and its 10 s summaries)
        const t0 = Date.now();
        while (Date.now() - t0 < 12000) await use();
        const after = await perf();
        if (after.passed !== at.passed) bad.push(`${after.passed - at.passed} llamadas pasaron la llave después de apagarla`);
        if (after.writer_running) bad.push('el hilo volvió');
        if (after.file_bytes !== at.file_bytes || after.file_mtime_ms !== at.file_mtime_ms) bad.push(`perf.jsonl cambió después de apagarla (${at.file_bytes} → ${after.file_bytes} bytes)`);
        console.log(`     (C1044: ${at.passed} llamadas hasta apagarla, ${after.passed - at.passed} después; perf.jsonl ${at.file_bytes} → ${after.file_bytes} bytes)`);
        // remembered: the next start of this copy (without the variable) stays off
        return bad.join(' · ');
      });
      await close();
      // the setting stays off: started again without BAKIN_TELEMETRY, nothing measures
      await open('telemetry-off', []);
      if (probe && probe.name === 'telemetry-off') {
        await check('C1044 nativo: apagada en Configuración, al volver a abrir sigue apagada', async () => {
          const file = path.join(work, 'home-telemetry-off', 'logs', 'perf.jsonl');
          const before = fs.statSync(file, { throwIfNoEntry: false });
          await native.invoke('view-photos').catch(() => {}); await sleep(400); await native.invoke('view-music').catch(() => {}); await sleep(2500);
          const p = (await call('GET', '/leaks?only=perf')).perf;
          const after = fs.statSync(file, { throwIfNoEntry: false });
          const bad = [];
          if (p.enabled || p.passed || p.writer_running) bad.push(`midió: ${JSON.stringify(p)}`);
          if (before?.size !== after?.size || before?.mtimeMs !== after?.mtimeMs) bad.push('perf.jsonl cambió');
          return bad.join(' · ');
        });
        await close();
      }
    }
    // ---- C1030 (the user, 2026-12-09: «el consumo va aumentando»): a long session on a library
    // shaped like theirs (tools/genmusic: 5181 songs, 2672 artists, 1426 albums, a generated ID3
    // cover per album, 4 generated pictures; the real index and player, muted). Cycles of scrolling
    // Todo/Artistas/Álbumes end to end and back, opening albums and artists, skipping songs, the
    // viewer, Configuración, a maximize-sized resize and back, minimize/restore and the tray. After
    // each cycle: committed memory (Bakin's own process) and the private working set (every
    // process, as the Task Manager). Bounded caches plateau; a leak climbs every cycle (the
    // backdrop of every size the window had stayed in GPUI's atlas: +30 MB a resize). Only when
    // the run includes it (it takes minutes): -Only 'C1030' runs just this.
    const memName = 'C1030 nativo: una sesión larga (5181 temas con portadas) no hace crecer la memoria ciclo a ciclo';
    if (!process.env.SMOKE_ONLY || new RegExp(process.env.SMOKE_ONLY, 'i').test(memName)) {
      const memHome = path.join(work, 'home-memory');
      const gen = (await import('node:url')).fileURLToPath(new URL('../tools/genmusic', import.meta.url));
      let genErr = '';
      try {
        execFileSync('go', ['-C', gen, 'run', '.', '-home', memHome, '-n', '5181', '-artists', '2672', '-albums', '1426', '-covers', '600', '-pictures', '4'], { stdio: 'pipe' });
      } catch (err) { genErr = String(err.stderr || err.message).slice(0, 300); }
      if (genErr) { failures.push(`${memName}: genmusic: ${genErr}`); console.log(`FAIL ${memName} — genmusic: ${genErr}`); }
      else await open('memory', [], { BAKIN_SAMPLE: '0', BAKIN_SAMPLE_COVERS: '0' });
      if (probe && probe.name === 'memory') {
        await check(memName, async () => {
          const until = async (f, ms = 8000) => { for (let i = 0; i < ms / 100; i++) { const v = await f().catch(() => null); if (v) return v; await sleep(100); } return null; };
          const tryInvoke = (id) => native.invoke(id).then(() => true, () => false);
          const committed = () => Number(ps(`[math]::Round((Get-Process -Id ${probe.proc.pid}).PrivateMemorySize64 / 1MB, 1).ToString([Globalization.CultureInfo]::InvariantCulture)`));
          const wheel = async (steps) => {
            for (const dir of [-1, 1]) for (let i = 0; i < steps; i++) await native.mouse('lib-grid', 'wheel', dir * 2400).catch(() => {});
          };
          await native.resize(1280, 840);
          if (!(await until(async () => ((await native.state()).published?.music?.rows ?? 0) > 5000 ? 1 : null, 120000))) return `la biblioteca no cargó: ${(await native.state()).published?.music?.rows} temas`;
          await sleep(2000);
          const cycles = [];
          for (let c = 1; c <= 5; c++) {
            await native.invoke('view-music');
            await native.invoke('mv-songs');
            await wheel(110);
            for (const [v, steps] of [['mv-artists', 120], ['mv-albums', 70]]) {
              await native.invoke(v);
              await until(async () => node(await native.tree(), 'group-0'), 8000);
              await wheel(steps);
              for (let g = 0; g < 3; g++) if (await tryInvoke(`group-${g}`)) { await sleep(300); await tryInvoke('mus-play'); await sleep(200); await tryInvoke('lib-back'); }
            }
            await native.invoke('mv-songs');
            for (let i = 0; i < 15; i++) { await native.mouse('player-next', 'right').catch(() => {}); await sleep(100); }
            await native.invoke('view-photos');
            if (await until(async () => node(await native.tree(), 'ph-0'), 6000)) {
              await native.invoke('ph-0');
              await sleep(400);
              for (let i = 0; i < 3; i++) { await native.keys('right'); await sleep(200); }
              await native.keys('escape');
            }
            await native.invoke('view-music');
            await native.invoke('btn-settings');
            for (const s of ['general', 'appearance', 'music', 'usage']) { await tryInvoke(`set-nav-${s}`); await sleep(250); }
            await native.keys('escape');
            await native.resize(1920, 1080); await sleep(1200); await native.resize(1280, 840); await sleep(1200);
            await native.window('minimize').catch(() => {}); await sleep(400); await native.window('restore').catch(() => {}); await sleep(400);
            await tryInvoke('win-close'); await sleep(600);
            await call('POST', '/system', { method: 'tray_click', params: { item: 'open' } }).catch(() => {});
            await sleep(2500);
            const th = (await native.state()).published?.thumbs ?? {};
            cycles.push({ c, commit: committed(), ws: memoryMB(), thumbs: Math.round((th.bytes ?? 0) / 1048576) });
          }
          console.log(`     (memoria por ciclo, MB: ${cycles.map((r) => `${r.c}: ${r.commit} comprometida / ${r.ws} privada, miniaturas ${r.thumbs}`).join(' · ')})`);
          const bad = [];
          const [c2, last] = [cycles[1], cycles[cycles.length - 1]];
          // C1030's numbers (measured 2026-12-09: 1280×840, a 1920×1080 resize every cycle): the
          // fixed build moves ±10 MB from cycle 2 on; the leak was +30 MB a cycle
          if (last.commit - c2.commit > 25) bad.push(`la memoria comprometida subió ${Math.round(last.commit - c2.commit)} MB del ciclo 2 al ${last.c} (${c2.commit} → ${last.commit})`);
          if (last.ws - c2.ws > 25) bad.push(`la privada subió ${last.ws - c2.ws} MB del ciclo 2 al ${last.c}`);
          if (cycles.some((r) => r.thumbs > 16)) bad.push('el caché de miniaturas pasó sus 16 MB');
          bad.push(nativeBudget('session_mb', Math.max(...cycles.map((r) => r.ws)), 'MB'));
          return bad.filter(Boolean).join(' · ');
        });
        await close();
      }
    }
    // ---- C1039 (the user, 2026-12-09: «No podemos tener fugas, hay que tener QA para esto»): the
    // leak suite, per action. Each of the user's actions repeated LEAK_REPS (20) times on the same
    // copy (the sample library, the real player muted, yt-dlp's stand-in); after every repetition
    // the probe's /leaks: committed memory, the Task Manager's, GPU memory, handles, GDI and USER
    // objects. After a warm-up (the first half), the slope of the last 10 (Theil–Sen: the median
    // of every pair's slope, so one burst doesn't decide) must stay under budgets.json's
    // `leak_*_per_rep`, unless the last 5 are flat (a plateau after a one-off step, seen with
    // search's handles: 1173 ×3, 1203, 1207 ×6); else that action fails by name. C1043: the same actions round and round for
    // BAKIN_SMOKE_SOAK_MIN minutes (ui-smoke.ps1 -Soak 60), only when asked, with the trend per hour.
    const leakName = (a) => `C1039 nativo: fugas por acción · ${a}`;
    const soakMin = Number(process.env.BAKIN_SMOKE_SOAK_MIN || 0);
    const soakName = `C1043 nativo: corrida larga (soak) de ${soakMin} min: la memoria y los handles no tienen tendencia`;
    const leakWanted = !process.env.SMOKE_ONLY || new RegExp(process.env.SMOKE_ONLY, 'i').test(leakName('x')) || new RegExp(process.env.SMOKE_ONLY, 'i').test('C1039') || (soakMin > 0 && new RegExp(process.env.SMOKE_ONLY, 'i').test(soakName));
    if (leakWanted && fakeYt) {
      const lkHome = path.join(work, 'home-leaks');
      const lkDl = path.join(work, 'leaks-descargas');
      fs.mkdirSync(lkHome, { recursive: true });
      fs.writeFileSync(path.join(lkHome, 'ui-settings.json'), JSON.stringify({ out_dir: lkDl }));
      await open('leaks', [], { BAKIN_QUEUE: 'rust', BAKIN_FAKE_YTDLP: fakeYt });
    }
    if (probe && probe.name === 'leaks') {
      const REPS = Math.max(12, Number(process.env.BAKIN_LEAK_REPS || 20));
      const WARM = REPS - 10;
      const lkDl = path.join(work, 'leaks-descargas');
      const until = async (f, ms = 8000) => { for (let i = 0; i < ms / 100; i++) { const v = await f().catch(() => null); if (v) return v; await sleep(100); } return null; };
      const sys = async (method, params = {}) => (await call('POST', '/system', { method, params })).result;
      const tryInvoke = (id) => native.invoke(id).then(() => true, () => false);
      const counters = async () => call('GET', '/leaks');
      const metrics = [['commit_mb', 'MB', 'comprometida'], ['tm_mb', 'MB', 'Administrador de tareas'], ['gpu_mb', 'MB', 'GPU'], ['handles', '', 'handles'], ['gdi', '', 'GDI'], ['user', '', 'USER']];
      // the median of the slopes of every pair of points (robust to one noisy sample)
      const theilSen = (ys) => {
        const s = [];
        for (let i = 0; i < ys.length; i++) for (let j = i + 1; j < ys.length; j++) if (Number.isFinite(ys[i]) && Number.isFinite(ys[j])) s.push((ys[j] - ys[i]) / (j - i));
        if (!s.length) return NaN;
        s.sort((a, b) => a - b);
        return s.length % 2 ? s[s.length >> 1] : (s[s.length / 2 - 1] + s[s.length / 2]) / 2;
      };
      const worst = {};
      let dlN = 0;
      const back = async () => {
        // never leave the window hidden, in the mini or with a dialog for the next action
        const m = await sys('mini_state').catch(() => null);
        if (m?.open) { await sys('mini_action', { name: 'Expand' }).catch(() => {}); await until(async () => { const x = await sys('mini_state'); return !x.open && x.window_shown; }, 3000); }
        if (m && !m.window_shown) { await native.window('show').catch(() => {}); await sleep(300); }
        for (let i = 0; i < 3 && (await native.state().catch(() => ({ dialogs: [] }))).dialogs?.length; i++) await native.keys('escape').catch(() => {});
      };
      const wheel = async (steps) => { for (const dir of [-1, 1]) for (let i = 0; i < steps; i++) await native.mouse('lib-grid', 'wheel', dir * 2400).catch(() => {}); };
      const actions = [
        ['reproducir, siguiente y adelantar', async () => {
          await native.mouse('player-next', 'right');
          await sleep(250);
          await native.mouse('player-seek', 'click').catch(() => {});
          await sleep(150);
        }],
        ['maximizar y restaurar', async () => {
          await native.window('maximize'); await sleep(700);
          await native.window('unmaximize'); await sleep(700);
        }],
        ['minimizar y restaurar', async () => {
          await native.window('minimize'); await sleep(300);
          await native.window('restore'); await sleep(400);
        }],
        ['ocultar y mostrar la ventana', async () => {
          await native.window('hide'); await sleep(300);
          await native.window('show'); await sleep(400);
        }],
        ['a la bandeja y de vuelta', async () => {
          await call('POST', '/invoke', { id: 'win-close', frame: false });
          await sleep(500);
          await sys('tray_click', { item: 'open' });
          await until(async () => (await sys('app_info')).window_shown, 4000);
          await sleep(500);
        }],
        ['modo mini y de vuelta', async () => {
          await sys('tray_click', { item: 'mini' });
          await until(async () => { const x = await sys('mini_state'); return x.open && !x.window_shown; }, 3000);
          await sleep(300);
          await sys('tray_click', { item: 'mini' });
          await until(async () => { const x = await sys('mini_state'); return !x.open && x.window_shown; }, 3000);
          await sleep(300);
        }],
        ['el visor de imágenes', async () => {
          await native.invoke('view-photos');
          if (!(await until(async () => node(await native.tree(), 'ph-0'), 4000))) throw new Error('Imágenes sin fotos');
          await native.invoke('ph-0');
          await sleep(300);
          for (let i = 0; i < 3; i++) { await native.keys('right'); await sleep(150); }
          await native.keys('escape');
          await sleep(200);
          await native.invoke('view-music');
        }],
        ['Configuración (abrir, recorrer y cerrar)', async () => {
          await native.invoke('btn-settings');
          for (const s of ['general', 'appearance', 'music', 'keys', 'usage']) { await tryInvoke(`set-nav-${s}`); await sleep(120); }
          await native.keys('escape');
          await sleep(150);
        }],
        ['cambiar de tema (Windows)', async () => {
          await native.window('theme'); await sleep(200);
          await native.window('settings'); await sleep(300);
        }],
        ['cambiar de aspecto', async () => {
          await native.invoke('btn-settings');
          await native.invoke('set-nav-appearance');
          await native.invoke('look-preset-cristal'); await sleep(500);
          await native.invoke('look-preset-original'); await sleep(500);
          await native.keys('escape');
        }],
        ['el tinte por portada', async () => {
          await native.mouse('player-next', 'right');
          await sleep(700);
        }, async (on) => {
          // «Con el color de la portada» on for this action only
          await native.invoke('btn-settings');
          await native.invoke('set-nav-appearance');
          if (node(await native.tree(), 'bg-tint')?.checked !== on) await native.invoke('bg-tint');
          await native.keys('escape');
        }],
        ['recorrer listas', async () => {
          await native.invoke('mv-songs');
          await wheel(25);
          await native.invoke('mv-artists');
          await wheel(15);
          await native.invoke('mv-albums');
          await wheel(15);
        }],
        ['abrir álbumes y artistas', async () => {
          for (const v of ['mv-artists', 'mv-albums']) {
            await native.invoke(v);
            for (let g = 0; g < 2; g++) if (await tryInvoke(`group-${g}`)) { await sleep(150); await tryInvoke('lib-back'); }
          }
          await native.invoke('mv-songs');
        }],
        ['búsqueda', async () => {
          await native.invoke('mv-songs');
          await native.invoke('lib-q');
          await native.keys('r o c k');
          await sleep(400);
          if (node(await native.tree(), 'lib-q-clear')) await native.invoke('lib-q-clear');
          await native.keys('escape');
          await sleep(200);
        }],
        ['descargar (yt-dlp falso)', async () => {
          dlN++;
          const id = `lk${String(dlN).padStart(9, '0')}`;
          const r = await native.engine('start', { mode: 'download', url: `https://www.youtube.com/watch?v=${id}`, options: { preset: 'bimusic' } });
          if (!r?.ok) throw new Error(`start: ${JSON.stringify(r)}`);
          await until(async () => (!(await native.engine('get_state')).queue.total ? true : null), 20000);
          // the song goes again (the library stays the same size: only the download's own work counts)
          const dir = path.join(lkDl, 'Música');
          for (const n of fs.existsSync(dir) ? fs.readdirSync(dir) : []) if (n.endsWith('.wav')) fs.rmSync(path.join(dir, n), { force: true });
          await sleep(300);
        }],
      ];
      await native.resize(1100, 720);
      await until(async () => ((await native.state()).published?.music?.rows ?? 0) > 0, 30000);
      await tryInvoke('mv-songs');
      await tryInvoke('mus-play');
      const table = [];
      for (const [name, act, setup] of actions) {
        await check(leakName(name), async () => {
          if (setup) await setup(true);
          const rows = [];
          let errors = 0, lastErr = '';
          try {
            for (let r = 0; r < REPS; r++) {
              try { await act(); } catch (err) { errors++; lastErr = err.message; await back(); }
              await sleep(250);
              rows.push(await counters());
            }
          } finally {
            await back();
            if (setup) await setup(false).catch(() => {});
          }
          if (errors > 2) return `la acción falló ${errors} de ${REPS} veces (${lastErr})`;
          const bad = [];
          const tail = rows.slice(WARM);
          const out = [];
          for (const [k, unit, label] of metrics) {
            const ys = tail.map((x) => x[k]);
            if (!ys.every(Number.isFinite)) { out.push(`${k} —`); continue; }
            // a leak still grows at the end; a one-off step (a pool or cache filling once) then flat is a plateau
            const late = theilSen(ys.slice(-5));
            const slope = Math.round((late > 0 ? theilSen(ys) : late) * 100) / 100;
            const max = budgets[`leak_${k}_per_rep`]?.max;
            worst[k] = Math.max(worst[k] ?? -Infinity, slope);
            out.push(`${k} ${rows[0][k]}→${rows.at(-1)[k]} (${slope >= 0 ? '+' : ''}${slope}/rep)`);
            if (Number.isFinite(max) && slope > max) bad.push(`${label} crece ${slope}${unit ? ' ' + unit : ''} por repetición en las últimas 10 (tope ${max}; ${ys.join(', ')})`);
          }
          table.push(`${name}: ${out.join(' · ')}`);
          console.log(`     (${name}: ${out.join(' · ')})`);
          return bad.join(' · ');
        });
      }
      if (table.length) {
        for (const [k, unit] of metrics) {
          const b = budgets[`leak_${k}_per_rep`];
          if (worst[k] === undefined || !b) continue;
          const v = Math.round(worst[k] * 100) / 100;
          measured.push({ key: `leak_${k}_per_rep`, value: v, unit: unit || '#', max: b.max, state: v > b.max ? 'FALLA' : 'ok' });
        }
      }
      // ---- C1043: the soak, only when asked (ui-smoke.ps1 -Soak <min>)
      if (soakMin > 0) {
        await check(soakName, async () => {
          const t0 = Date.now();
          const samples = [];
          let round = 0;
          while (Date.now() - t0 < soakMin * 60000) {
            const [, act] = actions[round % actions.length];
            try { await act(); } catch { await back(); }
            round++;
            if (round % actions.length === 0) {
              const c = await counters();
              samples.push({ min: (Date.now() - t0) / 60000, ...c });
              if (samples.length % 5 === 0) console.log(`     (soak ${samples.at(-1).min.toFixed(1)} min: ${metrics.map(([k]) => `${k} ${c[k]}`).join(' · ')})`);
            }
          }
          if (samples.length < 6) return `solo ${samples.length} vueltas en ${soakMin} min`;
          // the trend per hour after the first 10 % (warm-up), Theil–Sen over time
          const warm = samples.slice(Math.ceil(samples.length / 10));
          const perHour = (k) => {
            const s = [];
            for (let i = 0; i < warm.length; i++) for (let j = i + 1; j < warm.length; j++) if (Number.isFinite(warm[i][k]) && Number.isFinite(warm[j][k]) && warm[j].min > warm[i].min) s.push((warm[j][k] - warm[i][k]) / ((warm[j].min - warm[i].min) / 60));
            s.sort((a, b) => a - b);
            return s.length ? Math.round(s[s.length >> 1] * 10) / 10 : NaN;
          };
          const bad = [];
          const trend = [];
          for (const [k, unit, label] of metrics) {
            const h = perHour(k);
            trend.push(`${k} ${warm[0][k]}→${warm.at(-1)[k]} (${h >= 0 ? '+' : ''}${h}/h)`);
            const max = budgets[`soak_${k}_per_hour`]?.max;
            if (Number.isFinite(max) && h > max) bad.push(`${label} sube ${h}${unit ? ' ' + unit : ''} por hora (tope ${max})`);
            if (budgets[`soak_${k}_per_hour`]) measured.push({ key: `soak_${k}_per_hour`, value: h, unit: unit || '#', max: max ?? '—', state: h > max ? 'FALLA' : 'ok' });
          }
          console.log(`     (soak: ${round} acciones en ${soakMin} min, ${samples.length} muestras · ${trend.join(' · ')})`);
          return bad.join(' · ');
        });
      }
      await check('nativo: sin pánicos ni errores (fugas por acción)', noProblems);
      await close();
    }
    // ---- the component gallery: every base component at once
    await open('gallery', ['--gallery']);
    if (probe) {
      await check('C710 nativo: el vidrio tiene el borde de luz de glass-midas (más claro arriba a la derecha)', async () => {
        // glass-midas' refraction tier lights its rim from −60°: the top-right corner shines, the
        // top-left one barely (components/glass.rs). Before B13 (e) both corners were the same.
        // First thing in the gallery: later checks walk Tab through it and scroll it.
        const s = await native.screenshot('surface-frost');
        fs.writeFileSync(path.join(work, 'gallery-surface-frost.png'), s.png);
        const { w, px } = decodePng(s.png);
        const corner = (x0) => {
          let sum = 0;
          for (let y = 0; y < 12; y++) for (let x = x0; x < x0 + 12; x++) {
            const i = (y * w + x) * 4;
            sum += (px[i] + px[i + 1] + px[i + 2]) / 3;
          }
          return sum / 144;
        };
        const tl = corner(0), tr = corner(w - 12);
        return tr - tl >= 3 ? '' : `esquina derecha ${tr.toFixed(1)}, izquierda ${tl.toFixed(1)}: sin el borde de luz`;
      });
      await check('C177 nativo: cada control con nombre y ≥ 24 px', async () => {
        const t = await native.tree();
        const inter = t.nodes.filter((n) => n.interactive && n.visible);
        if (inter.length < 12) return `solo ${inter.length} controles`;
        const bad = [];
        const ids = new Set();
        for (const n of inter) {
          if (!n.label || !n.label.trim()) bad.push(`${n.id} sin nombre`);
          if (Math.min(n.bounds.w, n.bounds.h) < 24) bad.push(`${n.id} chico para clickear (${n.bounds.w}×${n.bounds.h})`);
          if (n.tab_index === null) bad.push(`${n.id} sin tab_index`);
          if (ids.has(n.id)) bad.push(`${n.id} repetido`);
          ids.add(n.id);
        }
        return bad.slice(0, 6).join(' · ');
      });
      await check('C177 nativo: Tab llega a cada control, en orden', async () => {
        const t = await native.tree();
        const expected = t.nodes.filter((n) => n.interactive).sort((a, b) => a.tab_index - b.tab_index).map((n) => n.id);
        const seen = [];
        for (let i = 0; i < expected.length; i++) seen.push((await native.keys('tab')).focused);
        const missing = expected.filter((id) => !seen.includes(id));
        if (missing.length) return `Tab no llega a ${missing.join(', ')} (recorrió ${seen.join(' → ')})`;
        if (seen.join() !== expected.join()) return `orden ${seen.join(' → ')} (esperado ${expected.join(' → ')})`;
        // and back
        const back = (await native.keys('shift-tab')).focused;
        if (back !== expected[expected.length - 2]) return `Shift+Tab volvió a ${back}`;
        return '';
      });
      await check('C175 nativo: invoke, mouse y teclas llegan a la ventana', async () => {
        const bad = [];
        // Tab to the button first (the gallery scrolls to what has the focus: after the Tab check
        // it's at the end), at most once around (it used to stop after 20 Tabs: with the kit the
        // ring is longer, Enter landed on another control and «Clics» stayed at 2)
        const t0 = await native.tree();
        let focused = t0.nodes.find((n) => n.focused)?.id ?? null;
        const stops = t0.nodes.filter((n) => n.interactive).length;
        for (let i = 0; i <= stops && focused !== 'btn-add-folder'; i++) focused = (await native.keys('tab')).focused;
        if (focused !== 'btn-add-folder') bad.push(`Tab no llegó al botón (${focused})`);
        await native.invoke('btn-add-folder');
        if (!/Clics: 1\b/.test(await text('label-hint'))) bad.push(`invoke: ${await text('label-hint')}`);
        await native.mouse('btn-add-folder', 'click');  // posted to our HWND: the window's own hit-test
        if (!/Clics: 2\b/.test(await text('label-hint'))) bad.push(`mouse: ${await text('label-hint')}`);
        await native.keys('enter');
        if (!/Clics: 3\b/.test(await text('label-hint'))) bad.push(`Enter: ${await text('label-hint')} (tiene que sumar uno)`);
        await native.keys('space');
        if (!/Clics: 4\b/.test(await text('label-hint'))) bad.push(`Espacio: ${await text('label-hint')} (tiene que sumar uno)`);
        // a dialog is modal and Escape closes it
        await native.invoke('btn-dialog');
        const open = await native.state();
        if (open.dialogs.join() !== 'dialog-confirm') bad.push(`diálogo: ${JSON.stringify(open.dialogs)}`);
        await native.keys('escape');
        const closed = await native.state();
        if (closed.dialogs.length) bad.push(`Escape no cerró ${closed.dialogs.join()}`);
        return bad.join(' · ');
      });
      await check('C177 nativo: sin texto cortado a 1280/980/720 (galería)', () => widthsProblems(['label-long']));
      await native.resize(1100, 720);
      await check('C182 nativo: cada parada de Tab muestra el anillo de foco (galería)', ringProblems);
      await check('C183 nativo: mano en lo clickeable y en las barras (galería)', cursorProblems);
      await check('C176 nativo: la captura de un control', async () => {
        const s = await native.screenshot('btn-download');
        fs.writeFileSync(path.join(work, 'gallery-btn-download.png'), s.png);
        const n = node(await native.tree(), 'btn-download');
        if (s.size !== `${Math.round(n.bounds_px.w)}x${Math.round(n.bounds_px.h)}`) return `recorte ${s.size} para ${JSON.stringify(n.bounds_px)}`;
        return s.lit > 0.5 ? '' : `${Math.round(s.lit * 100)} % con imagen`;
      });
      await check('C176 nativo: nunca tuvo el primer plano (galería)', neverForeground);
      await check('nativo: sin pánicos ni errores (galería)', noProblems);
      await close();
    }

    // ---- Bakin's own pieces (bakin --gallery bakin)
    await open('bakin', ['--gallery', 'bakin']);
    if (probe) {
      await check('C182 nativo: cada parada de Tab muestra el anillo de foco (piezas de Bakin)', ringProblems);
      await check('C183 nativo: mano en lo clickeable y en las barras (piezas de Bakin)', cursorProblems);
      // C1032 (the user's screenshot, 2026-12-09: a soundtrack's artist list ran under ⤨ ⏮ ▶ ⏭ 🔁)
      // and C1033 (the controls on top, the progress bar under them)
      await check('C1033 nativo: controles arriba, barra abajo; el tema no pisa los controles (piezas de Bakin)', () => playerBarProblems(false));
      await check('C176 nativo: nunca tuvo el primer plano (piezas de Bakin)', neverForeground);
      await check('nativo: sin pánicos ni errores (piezas de Bakin)', noProblems);
      await close();
    }
    // the player bar alone with its second, long one (a soundtrack's title and artist list)
    await open('piece-player', ['--piece', 'player-bar']);
    if (probe) {
      await check('C1032/C1033 nativo: un título y artistas larguísimos se cortan con «…» antes de los controles; controles arriba, barra abajo', () => playerBarProblems(true));
      await close();
    }
    async function playerBarProblems(long) {
        const bad = [];
        const hit = (a, b) => a && b && a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
        try {
          for (const w of [1280, 980, 720]) {
            await native.resize(w, 900);
            await sleep(200);
            const t = await native.tree();
            for (const bar of ['player', 'player-b']) {
              const n = (part) => node(t, `${bar}-${part}`);
              const title = n('title'), sub = n('subtitle');
              // the long one (player-b) only in the piece's own window (`--piece player-bar`)
              if (!title || !sub) { if (bar === 'player' || long) bad.push(`${w} ${bar}: sin título o artistas en el árbol`); continue; }
              const centre = ['shuffle', 'prev', 'play', 'next', 'repeat', 'seek'].map(n).filter(Boolean);
              for (const m of [title, sub]) {
                const on = centre.filter((c) => hit(m.bounds, c.bounds)).map((c) => c.id);
                if (on.length) bad.push(`${w} ${m.id} pisa ${on.join(', ')}`);
                const shuffle = n('shuffle')?.bounds;
                if (shuffle && m.bounds.x + m.bounds.w > shuffle.x + 1) bad.push(`${w} ${m.id} llega hasta los controles`);
              }
              if (bar === 'player-b' && !(title.clipped && sub.clipped)) bad.push(`${w} ${bar}: el texto largo no se corta (título ${title.clipped}, artistas ${sub.clipped})`);
              // C1033: the buttons above the bar, its times at both ends
              const play = n('play')?.bounds, seek = n('seek')?.bounds;
              if (play && seek && !(play.y + play.h <= seek.y + 1)) bad.push(`${w} ${bar}: la barra de progreso no quedó debajo de los controles`);
            }
          }
        } finally {
          await native.resize(1100, 720);
        }
        return bad.join(' · ');
    }

    // ---- the mini (PLAN-1.0 α2): `bakin --mini`, the player in the same process, the tray. The
    // checks of today's web mini (C36, C41, C60, C61, C67, C68, C77, C107) with the same numbers,
    // and C116 (the phase's gate), C190–C193. A 200 s WAV (silent: BAKIN_MUTE) is the queue, its
    // .lrc beside it; covers are generated (BAKIN_SAMPLE_COVERS).
    const miniHome = path.join(work, 'home-mini');
    const seedMini = () => {
      fs.mkdirSync(path.join(miniHome, 'music'), { recursive: true });
      const song = path.join(work, 'tema.wav');
      if (!fs.existsSync(song)) {
        const rate = 8000, n = rate * 200, b = Buffer.alloc(44 + n * 2);
        b.write('RIFF', 0); b.writeUInt32LE(36 + n * 2, 4); b.write('WAVEfmt ', 8); b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20);
        b.writeUInt16LE(1, 22); b.writeUInt32LE(rate, 24); b.writeUInt32LE(rate * 2, 28); b.writeUInt16LE(2, 32); b.writeUInt16LE(16, 34);
        b.write('data', 36); b.writeUInt32LE(n * 2, 40);
        for (let i = 0; i < n; i++) b.writeInt16LE(Math.round(3000 * Math.sin(i * 440 / rate * 6.283)), 44 + i * 2);
        fs.writeFileSync(song, b);
        fs.writeFileSync(path.join(work, 'tema.lrc'), '[00:00.00]Primera línea de la letra\n[00:05.00]Segunda línea\n');
      }
      fs.writeFileSync(path.join(miniHome, 'music', 'player.json'), JSON.stringify({ tracks: [{ id: 'smoke-1', path: song, name: 'tema.wav', title: 'Tema de prueba', artist: 'Artista de prueba', album: 'Disco de prueba', duration: 200 }], order: [0], pos: 0, time: 0, volume: 0.8 }));
    };
    seedMini();
    const mini = async () => (await native.state()).published?.mini ?? {};
    const vp = (m) => ({ w: m.viewport?.[0], h: m.viewport?.[1] });
    const act = (name) => native.action(`mini::${name}`);
    const ids = (t) => t.nodes.filter((n) => n.visible).map((n) => n.id);
    const lab = (r, g, b) => {
      const lin = (v) => { v /= 255; return v > 0.04045 ? ((v + 0.055) / 1.055) ** 2.4 : v / 12.92; };
      const [R, G, B] = [lin(r), lin(g), lin(b)];
      const f = (t) => (t > 0.008856 ? Math.cbrt(t) : 7.787 * t + 16 / 116);
      const [x, y, z] = [(R * 0.4124 + G * 0.3576 + B * 0.1805) / 0.95047, R * 0.2126 + G * 0.7152 + B * 0.0722, (R * 0.0193 + G * 0.1192 + B * 0.9505) / 1.08883].map(f);
      return [116 * y - 16, 500 * (x - y), 200 * (y - z)];
    };
    // ΔE (CIE76) ≤ 16 on all but 0,5 % of the pixels (PLAN-1.0 §8, layer 3)
    const golden = async (name) => {
      const shot = await native.screenshot();
      const file = new URL(`./goldens/${name}.png`, import.meta.url);
      fs.writeFileSync(path.join(work, `${name}.png`), shot.png);
      if (process.env.BAKIN_GOLDEN_UPDATE === '1' || !fs.existsSync(file)) {
        fs.mkdirSync(new URL('./goldens/', import.meta.url), { recursive: true });
        fs.writeFileSync(file, shot.png);
        return `${name}: referencia nueva (packaging/goldens/${name}.png), revisarla y volver a correr`;
      }
      const a = decodePng(shot.png), b = decodePng(fs.readFileSync(file));
      if (a.w !== b.w || a.h !== b.h) return `${name}: ${a.w}×${a.h}, la referencia ${b.w}×${b.h}`;
      let off = 0;
      for (let i = 0; i < a.px.length; i += 4) {
        const [l1, a1, b1] = lab(a.px[i], a.px[i + 1], a.px[i + 2]), [l2, a2, b2] = lab(b.px[i], b.px[i + 1], b.px[i + 2]);
        if (Math.hypot(l1 - l2, a1 - a2, b1 - b2) > 16) off++;
      }
      const share = off / (a.w * a.h);
      return share > 0.005 ? `${name}: ${(share * 100).toFixed(2)} % de los píxeles distintos (máximo 0,5 %)` : '';
    };
    // first as it ships: the real cover lookup (this WAV has none: a cover that can't be made must
    // not keep the window drawing, found in α2), then with generated covers for the rest
    delete process.env.BAKIN_SAMPLE_COVERS;
    await open('mini', ['--mini']);
    if (probe) {
      await check('C116 nativo: el mini en sus presupuestos (≤ 45 MB, < 250 ms, quieto sin cuadros ni CPU, sin WebView)', async () => {
        const bad = [];
        const m0 = await native.metrics();
        const first = m0.measure?.first_frame_ms ?? m0.first_frame_ms;
        budget('mini_first_frame_ms', Math.round(first), 'ms');
        if (!(first < 250)) bad.push(`primer cuadro a los ${Math.round(first)} ms (meta < 250)`);
        await sleep(3000);
        const mb = memoryMB();
        budget('mini_mb', mb, 'MB');
        if (!(mb <= 45)) bad.push(`${mb} MB (meta ≤ 45)`);
        const names = (await native.metrics()).processes.map((p) => p.name.toLowerCase());
        if (names.some((n) => n.includes('webview'))) bad.push(`procesos: ${names.join(', ')}`);
        // paused, nothing moving: no frames (OPT C2: a tick a second only while it plays)
        // 60 s in six windows of 10 s; the median is the number (QA C610: one burst in 30 s
        // read 0.12–0.13 % against 0.1 on a build that read 0.02 % the next run)
        const f0 = (await native.metrics()).frames;
        const cpu = cpuIdle(10, 6);
        const f1 = (await native.metrics()).frames;
        const perMin = Math.max(0, f1 - f0 - 1);  // a minute; the /metrics call itself draws one
        budget('idle_frames_per_min', perMin, '/min', { max: 5 });
        if (perMin > 5) bad.push(`${perMin} cuadros por minuto quieto (≤ 5)`);
        budget('mini_cpu_pct', cpu.median, '%');
        console.log(`     CPU del mini quieto: mediana ${cpu.median} %, 60 s ${cpu.all} %, ventanas ${cpu.windows.join(' / ')}`);
        if (!(cpu.median <= 0.1)) bad.push(`CPU ${cpu.median} % quieto (mediana de 6 × 10 s: ${cpu.windows.join(' / ')})`);
        return bad.join(' · ');
      });
      await check('C176 nativo: abre sin robar el foco (mini)', neverForeground);
      await close();
    }
    process.env.BAKIN_SAMPLE_COVERS = '1';
    await open('mini', ['--mini']);
    if (probe) {
      await check('modo mínimo nativo: barra con todo a la vista, tarjeta, ⋯ con lo demás (C60, C61, C67, C68, C107)', async () => {
        const bad = [];
        await act('ShowBar');
        let m = await mini(), t = await native.tree();
        if (m.layout !== 'bar' || vp(m).w > 440 || vp(m).h > 70) bad.push(`la barra: ${m.layout} ${JSON.stringify(vp(m))} (420×64)`);
        const buttons = t.nodes.filter((n) => n.interactive && n.visible).map((n) => n.id);
        if (buttons.join() !== 'm-prev,m-play,m-next,m-expand,m-more') bad.push(`botones de la barra: ${buttons}`);
        const title = node(t, 'm-title');
        if (!(title?.bounds.w >= 120) || !node(t, 'm-artist')?.visible || !node(t, 'm-time')?.visible) bad.push(`el tema no se ve entero: ${JSON.stringify(title?.bounds)}`);
        // the card: the cover, square; its controls only on hover; title and time apart (C68)
        await act('ShowCard');
        await act('HoverOff');
        m = await mini(); t = await native.tree();
        if (m.layout !== 'card' || Math.abs(vp(m).w - vp(m).h) > 2) bad.push(`la tarjeta: ${JSON.stringify(vp(m))}`);
        if (ids(t).some((id) => ['m-play', 'm-title', 'm-expand'].includes(id))) bad.push(`la tarjeta en reposo muestra ${ids(t)}`);
        await act('HoverOn');
        t = await native.tree();
        for (const id of ['m-expand', 'm-more', 'm-prev', 'm-play', 'm-next', 'm-title', 'm-time', 'm-grip']) if (!node(t, id)?.visible) bad.push(`con el mouse encima falta ${id}`);
        const tt = node(t, 'm-title')?.bounds, tm = node(t, 'm-time')?.bounds;
        if (tt && tm && tt.y + tt.h > tm.y + 1 && tt.y < tm.y + tm.h - 1 && tt.x + tt.w > tm.x + 1) bad.push('en la tarjeta el título se pisa con el tiempo');
        await act('HoverOff');
        // ⋯: a vertical menu in room the window makes, under the song, «Cerrar…» last; back to size (C61, C67, C107)
        await act('ShowBar');
        await native.invoke('m-more');
        m = await mini(); t = await native.tree();
        const items = t.nodes.filter((n) => n.role === 'menuitem' && n.visible);
        const menu = node(t, 'm-menu')?.bounds;
        if (m.pop !== 'menu' || vp(m).h - 64 < 100) bad.push(`⋯ no hizo lugar: ${JSON.stringify({ pop: m.pop, ...vp(m) })}`);
        if (items.map((n) => n.id).join() !== 'mm-top,mm-layout,mm-gaming,mm-tray') bad.push(`el menú ⋯: ${items.map((n) => n.id)}`);
        if (items.map((n) => n.label).join('|') !== 'Siempre encima|Ver como tarjeta|Modo gaming|Cerrar y seguir en la bandeja') bad.push(`textos de ⋯: ${items.map((n) => n.label).join(' | ')}`);
        if (new Set(items.map((n) => Math.round(n.bounds.y))).size !== items.length) bad.push('el menú no es vertical');
        const songTop = m.pop_up > 0 ? vp(m).h - 64 : 0;
        if (menu && menu.y < songTop + 64 - 1 && menu.y + menu.h > songTop + 1) bad.push('el menú tapa el tema');
        if (menu && (menu.y < -1 || menu.y + menu.h > vp(m).h + 1)) bad.push('el menú no entra en la ventana');
        await native.invoke('m-more');
        m = await mini();
        if (m.pop || vp(m).h !== 64) bad.push(`al cerrar ⋯ la ventana quedó en ${JSON.stringify(vp(m))}`);
        return bad.join(' · ');
      });
      await check('modo mínimo nativo: la rueda es el volumen, dicho sobre el tema (C77)', async () => {
        await act('ShowBar');
        await native.mouse({ x: 140, y: 20 }, 'wheel', -120);
        const t = await native.tree();
        const note = node(t, 'm-volnote');
        return note?.visible && /^Volumen \d+ %$/.test(note.text ?? '') ? '' : `la rueda no muestra el volumen: «${note?.text}»`;
      });
      await check('C193 nativo: la letra local, la línea que suena, en la tarjeta', async () => {
        await act('ShowCard');
        await act('HoverOff');
        const l = node(await native.tree(), 'm-lyric');
        await act('ShowBar');
        return l?.text === 'Primera línea de la letra' ? '' : `la tarjeta muestra «${l?.text}»`;
      });
      await check('C191/C1005 nativo: la bandeja del mini: solo lo que hace algo (sin cola ni fondos en este proceso, nada gris)', async () => {
        const tray = (await native.state()).published?.tray;
        if (!tray) return 'no hay ícono en la bandeja';
        const want = [['open', 'Abrir Bakin', true], ['mini', 'Modo mínimo', true], ['quit', 'Salir de Bakin', true]];
        const got = tray.items.map((i) => [i.id, i.text, i.enabled]);
        if (JSON.stringify(got) !== JSON.stringify(want)) return `el menú de la bandeja: ${JSON.stringify(got)}`;
        return tray.tooltip === 'Bakin' ? '' : `tooltip «${tray.tooltip}»`;
      });
      await check('C190 nativo: modo gaming con la pregunta una sola vez, clics que pasan y borde punteado', async () => {
        const bad = [];
        await act('ShowBar');
        await native.invoke('m-more');
        await native.invoke('mm-gaming');
        let m = await mini();
        const ask = (await native.tree()).nodes.find((n) => n.id === 'm-ask');
        if (m.pop !== 'ask' || !ask) bad.push(`la primera vez no preguntó: ${m.pop}`);
        await native.invoke('m-ask-yes');
        m = await mini();
        let s = await native.state();
        if (!m.through || !m.click_through || m.layout !== 'info' || vp(m).w !== 340 || vp(m).h !== 56) bad.push(`activado: ${JSON.stringify({ through: m.through, click: m.click_through, layout: m.layout, ...vp(m) })}`);
        if (s.published.tray_mouse !== true) bad.push('la bandeja no habilitó «Salir del modo gaming»');
        const mm = s.published.tray?.items.find((i) => i.id === 'mini_mouse');
        if (!mm?.enabled || mm.text !== 'Salir del modo gaming') bad.push(`«Salir del modo gaming» no apareció: ${JSON.stringify(s.published.tray?.items)}`);
        await act('ThroughOff');
        m = await mini(); s = await native.state();
        if (m.through || m.click_through || s.published.tray_mouse !== false) bad.push('no volvió del modo gaming');
        if (s.published.tray?.items.some((i) => i.id === 'mini_mouse')) bad.push('«Salir del modo gaming» quedó sin modo gaming');
        // the second time, straight on
        await native.invoke('m-more');
        await native.invoke('mm-gaming');
        m = await mini();
        if (!m.through || m.pop) bad.push(`la segunda vez: ${JSON.stringify({ through: m.through, pop: m.pop })}`);
        await act('ThroughOff');
        return bad.join(' · ');
      });
      await check('C116 nativo: tres capturas iguales a las de referencia (barra, tarjeta, modo gaming)', async () => {
        await act('ShowBar');
        await act('HoverOff');
        await native.action('mini::ClosePop');
        await sleep(1500);  // the wheel's note is gone
        const bad = [await golden('mini-bar')];
        await act('ShowCard');
        await act('HoverOff');
        bad.push(await golden('mini-card'));
        await act('ThroughOn');
        bad.push(await golden('mini-info'));
        await act('ThroughOff');
        await act('ShowBar');
        return bad.filter(Boolean).join(' · ');
      });
      await check('C182 nativo: cada parada de Tab muestra el anillo de foco (mini)', ringProblems);
      await check('C183 nativo: mano en lo clickeable (mini)', cursorProblems);
      await check('modo mínimo nativo (C36, C41)', async () => {
        const bad = [];
        await act('ShowBar');
        let m = await mini();
        if (m.title !== 'Tema de prueba') bad.push(`muestra «${m.title}» y el reproductor tiene «Tema de prueba»`);
        await act('ShowCard');
        m = await mini();
        if (m.layout !== 'card' || vp(m).w > 410 || Math.abs(vp(m).w - vp(m).h) > 2) bad.push(`tarjeta: ${JSON.stringify(vp(m))}`);
        // ten notches down, 5 % each, from where it was (0.24: the wheel, no slider)
        const before = m.volume;
        for (let i = 0; i < 10; i++) await native.mouse({ x: 100, y: 100 }, 'wheel', -120);
        await sleep(400);
        m = await mini();
        if (Math.abs(m.volume - Math.max(0, before - 0.5)) > 0.02) bad.push(`la rueda no bajó el volumen: ${before} → ${m.volume}`);
        await act('ThroughOn');
        m = await mini();
        if (!m.through || m.layout !== 'info') bad.push(`transparente: ${JSON.stringify({ through: m.through, layout: m.layout })}`);
        await act('ThroughOff');
        m = await mini();
        if (m.through || m.layout !== 'card') bad.push(`al volver de transparente: ${m.layout}`);
        for (let i = 0; i < 10; i++) await native.mouse({ x: 100, y: 100 }, 'wheel', 120);  // the volume back
        // it opens again as it was (mini.json), with the song and the volume the player kept
        await close();
        await launch('mini', ['--mini']);
        m = await mini();
        if (m.layout !== 'card') bad.push(`no recordó la forma: ${m.layout}`);
        if (m.title !== 'Tema de prueba') bad.push(`al volver a abrir: «${m.title}»`);
        // ⤢ (or a double click, or Esc): the full window, and the mini closes
        await act('ShowBar');
        const old = probe.port;
        await act('Expand').catch(() => {});
        const file = path.join(miniHome, 'probe.json');
        for (let i = 0; i < 50; i++) {
          await sleep(100);
          try { const p = JSON.parse(fs.readFileSync(file, 'utf8')); if (p.port !== old) { probe.port = p.port; probe.token = p.token; break; } } catch { /* being written */ }
        }
        if (probe.port === old) return [...bad, 'con ⤢ no se abrió la ventana completa'].join(' · ');
        const s = await native.state();
        if (s.window.viewport.w < 500) bad.push(`la ventana completa mide ${JSON.stringify(s.window.viewport)}`);
        if (s.foreground.owned) bad.push('la ventana completa tomó el primer plano');
        return bad.join(' · ');
      });
      await check('nativo: sin pánicos ni errores (mini)', noProblems);
      await close();
    }
    // ---- C750–C754 (the user's report: ⋯ «se extiende la pestaña de más»): no Windows frame
    // around the grown window; it grows exactly what the menu needs, from the song's side, near
    // the top (down) and the bottom (up) of the work area, at the bar and the narrowest card; back
    // to its height and place when it closes; ⋯ › «Modo gaming» › «Cancelar» doesn't drift
    for (const where of ['down', 'up']) {
      const roomHome = path.join(work, `home-mini-room-${where}`);
      fs.mkdirSync(roomHome, { recursive: true });
      fs.writeFileSync(path.join(roomHome, 'mini.json'), JSON.stringify({ remember: true, layout: 'bar', card: 160 }));
      const args = ['--mini'];
      let roomEnv;
      if (where === 'up') {
        // the window lives off every monitor (BAKIN_PROBE_OFFSCREEN, QA C730), where no screen
        // ends: a first launch tells where the probe puts it, then the copy is given a work area
        // whose bottom is 30 px under it (BAKIN_FAKE_WORK_AREAS), so ⋯ must open upwards
        await open(`mini-room-${where}`, args);
        const b = probe ? (await native.state()).window.bounds : null;
        await close();
        if (!b) { failures.push('C750 nativo: sin el lugar de la ventana'); continue; }
        const bottom = Math.round(b.y + b.h + 30);
        roomEnv = { BAKIN_FAKE_WORK_AREAS: `${Math.round(b.x) - 40},${bottom - 1000},2000,1000` };
      }
      await open(`mini-room-${where}`, args, roomEnv);
      if (!probe) continue;
      await check(`C750 + C770 nativo: ⋯ agranda el mini solo lo que pide el menú, la canción no salta y vuelve (${where === 'down' ? 'abajo' : 'arriba'})`, async () => {
        const bad = [];
        for (const shape of ['ShowBar', 'ShowCard']) {
          await act(shape);
          await act('HoverOn');
          await sleep(300);
          const closed = { ...(await native.state()).window.bounds };
          // C770: where the song sits inside the window (its ⋯), to see it doesn't jump
          const moreAt = async () => node(await native.tree(), 'm-more')?.bounds;
          const restMore = await moreAt();
          for (const pop of ['menu', 'ask']) {
            await native.invoke('m-more');
            if (pop === 'ask') await native.invoke('mm-gaming');
            await sleep(400);
            const s = await native.state(), m = s.published.mini, open = s.window.bounds;
            const box = node(await native.tree(), pop === 'menu' ? 'm-menu' : 'm-ask')?.bounds;
            const tag = `${shape.slice(4)} ${pop}`;
            if (m.frame) bad.push(`${tag}: Windows dibuja un marco alrededor de la ventana`);
            if (!box) { bad.push(`${tag}: no se ve`); continue; }
            const need = Math.ceil(box.h + 12), grew = open.h - closed.h;
            if (grew > need + 2 || grew < need - 1) bad.push(`${tag}: creció ${grew} px, el menú pide ${need}`);
            if (Math.abs(open.x - closed.x) > 1 || Math.abs(open.w - closed.w) > 1) bad.push(`${tag}: cambió de ancho o de lugar`);
            const edge = where === 'up' ? Math.abs(open.y + open.h - closed.y - closed.h) : Math.abs(open.y - closed.y);
            if ((where === 'up') !== (m.pop_up > 0) || edge > 1) bad.push(`${tag}: creció del lado equivocado (pop_up ${m.pop_up})`);
            // C770 (the user saw the window stretch as ⋯ opened): the song stays put on screen, so
            // inside the window it moves down exactly the room made above it; the pop fits inside
            const nowMore = await moreAt();
            if (restMore && nowMore) {
              const moved = nowMore.y - restMore.y, want = where === 'up' ? grew : 0;
              if (Math.abs(moved - want) > 1) bad.push(`C770 ${tag}: la canción se movió ${moved} px dentro de la ventana (debía ${want})`);
            }
            if (box.y < -0.5 || box.y + box.h > open.h + 0.5) bad.push(`C770 ${tag}: el menú no entra en la ventana (${JSON.stringify(box)}, alto ${open.h})`);
            if (pop === 'menu') {
              if (Math.abs(box.x + box.w - (open.w - 8)) > 1 || box.w > 260.5) bad.push(`${tag}: el menú no está a la derecha (${JSON.stringify(box)})`);
              const items = (await native.tree()).nodes.filter((n) => n.role === 'menuitem' && n.visible);
              if (items.map((n) => n.id).join() !== 'mm-top,mm-layout,mm-gaming,mm-tray') bad.push(`${tag}: ${items.map((n) => n.id)}`);
              if (shape === 'ShowBar' && items.some((n) => Math.abs(n.bounds.h - 29) > 0.5)) bad.push(`${tag}: ítems de ${items.map((n) => n.bounds.h)} px (29)`);
              if (items.some((n) => n.bounds.x + n.bounds.w > box.x + box.w + 0.5)) bad.push(`${tag}: un ítem se sale del menú`);
              await native.invoke('m-more');
            } else await native.invoke('m-ask-no');
            await sleep(400);
            const back = (await native.state()).window.bounds;
            if (['x', 'y', 'w', 'h'].some((k) => Math.abs(back[k] - closed[k]) > 1)) bad.push(`${tag}: al cerrar quedó en ${JSON.stringify(back)}, era ${JSON.stringify(closed)}`);
            const backMore = await moreAt();
            if (restMore && backMore && Math.abs(backMore.y - restMore.y) > 1) bad.push(`C770 ${tag}: al cerrar la canción quedó ${backMore.y - restMore.y} px corrida`);
          }
        }
        return bad.join(' · ');
      });
      await close();
    }
    // ---- the system layer without Tauri (PLAN-1.0 β B2, QA C350–C359): the tray, global
    // shortcuts, «Iniciar con Windows», a second launch, the updater's rules in a copy. Whatever
    // would touch the user's Windows is a fake under BAKIN_HOME; the real keys are read before
    // and after (only compared, never printed) to prove it.
    const realSystem = () => ps(`
      $r = (Get-ItemProperty 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Run' -Name Bakin -ErrorAction SilentlyContinue).Bakin
      $a = (Get-ItemProperty 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run' -Name Bakin -ErrorAction SilentlyContinue).Bakin
      $c = (Get-ItemProperty 'HKCU:\\Software\\Classes\\bakin\\shell\\open\\command' -ErrorAction SilentlyContinue).'(default)'
      "$r|$($a -join ',')|$(Test-Path 'HKCU:\\Software\\Classes\\bakin')|$c"`);
    const realBefore = realSystem();
    const sysHome = path.join(work, 'home-sys');
    const sysEnv = { BAKIN_FAKE_HOTKEYS_TAKEN: 'ctrl+shift+KeyG,ctrl+alt+KeyT' };
    const sys = async (method, params = {}) => (await call('POST', '/system', { method, params })).result;
    const readJson = (f) => JSON.parse(fs.readFileSync(f, 'utf8'));
    const shown = async () => (await sys('app_info')).window_shown;
    const playing = async () => (await sys('update_status')).music;
    await open('sys', [], sysEnv);
    if (probe) {
      // a song playing (the sample player): «Reproducir» in Música › Canciones
      await native.resize(1280, 840);
      try { await native.invoke('mv-songs'); await native.invoke('mus-play'); } catch { /* checked below */ }
      await check('C352 nativo: una copia de prueba nunca toca los atajos, el inicio con Windows ni bakin:// reales', async () => {
        const bad = [];
        const info = await sys('app_info');
        if (info.registrar !== 'fake') bad.push(`atajos: ${info.registrar}`);
        if (info.autolaunch_store !== 'fake') bad.push(`inicio con Windows: ${info.autolaunch_store}`);
        if (!info.test_copy) bad.push('no se sabe copia de prueba');
        const reg = readJson(path.join(sysHome, 'hotkeys-registered.json'));
        if (reg.registrar !== 'fake') bad.push(`registro: ${JSON.stringify(reg)}`);
        await sys('autolaunch_set', { on: true });
        if (!readJson(path.join(sysHome, 'autolaunch.json')).value?.includes('--background')) bad.push('el inicio con Windows falso no se escribió');
        await sys('autolaunch_set', { on: false });
        if (realSystem() !== realBefore) bad.push('cambió el registro real (Run, StartupApproved o bakin://)');
        if (fs.existsSync(path.join(sysHome, 'notifications.jsonl'))) bad.push('quiso mostrar una notificación de Windows');
        return bad.join(' · ');
      });
      await check('C350 nativo: la bandeja de la ventana principal, como la de hoy', async () => {
        const bad = [];
        const tray = (await native.state()).published?.tray;
        if (!tray || tray.icons !== 1) return `ícono: ${JSON.stringify(tray)}`;
        // C1005: only what has something to do (this copy has no queue and no rotation)
        const want = [['open', 'Abrir Bakin', true], ['mini', 'Modo mínimo', true], ['quit', 'Salir de Bakin', true]];
        const got = tray.items.map((i) => [i.id, i.text, i.enabled]);
        if (JSON.stringify(got) !== JSON.stringify(want)) bad.push(`el menú: ${JSON.stringify(got)}`);
        if (JSON.stringify(tray.separators_after) !== '["mini"]') bad.push(`separadores: ${JSON.stringify(tray.separators_after)}`);
        if (!tray.tooltip.startsWith('Bakin')) bad.push(`tooltip «${tray.tooltip}»`);
        // an item that isn't in this binary yet says so instead of doing nothing
        // it opens the mini now (C395; the big window hides): a second click brings the window back
        await sys('tray_click', { item: 'mini' });
        await sleep(400);
        if (!(await sys('mini_state')).open) bad.push('«Modo mínimo» no abrió el mini');
        await sys('tray_click', { item: 'mini' });
        await sleep(400);
        if ((await native.state()).published?.system_last_action?.action !== 'mini') bad.push('«Modo mínimo» no llegó');
        if (!(await sys('app_info')).tray) bad.push('la ventana no sabe que hay bandeja');
        return bad.join(' · ');
      });
      await check('C353 nativo: un atajo que tiene otro programa se guarda, se avisa y no falla callado', async () => {
        const bad = [];
        const l = await sys('hotkeys_get');
        const g = l.find((a) => a.id === 'gaming');
        if (g?.state !== 'taken' || g.active) bad.push(`Modo gaming: ${JSON.stringify(g)}`);
        const notices = (await native.state()).published?.system_notices ?? [];
        if (!notices.some((n) => n.includes('Ctrl+Shift+G') && n.includes('otro programa'))) bad.push(`al abrir no avisó: ${JSON.stringify(notices)}`);
        const tip = (await native.state()).published?.tray?.tooltip ?? '';
        if (!tip.includes('atajo')) bad.push(`el tooltip no lo dice: «${tip}»`);
        const r = await sys('hotkeys_set', { action: 'next', combo: 'ctrl+alt+t' });
        if (r.state !== 'taken' || !r.warning?.includes('Ctrl+Alt+T')) bad.push(`al elegir una tomada: ${JSON.stringify(r)}`);
        if (readJson(path.join(sysHome, 'hotkeys.json')).next !== 'ctrl+alt+KeyT') bad.push('no la guardó');
        if (readJson(path.join(sysHome, 'hotkeys-registered.json')).registered.includes('ctrl+shift+KeyG')) bad.push('figura tomada por Bakin');
        await sys('hotkeys_set', { action: 'next', combo: '' });
        return bad.join(' · ');
      });
      await check('C351 nativo: atajos globales: poner, apretar, conflicto, pausa al grabar y «Sin atajo»', async () => {
        const bad = [];
        const reg = () => readJson(path.join(sysHome, 'hotkeys-registered.json')).registered;
        let r = await sys('hotkeys_set', { action: 'toggle', combo: 'Ctrl+Alt+P' });
        if (r.state !== 'active' || r.warning) bad.push(`poner: ${JSON.stringify(r)}`);
        if (!reg().includes('ctrl+alt+KeyP')) bad.push('no la tomó');
        const p0 = await playing();
        const pr = await sys('hotkey_press', { combo: 'ctrl+alt+p' });
        if (pr.action !== 'toggle') bad.push(`apretar: ${JSON.stringify(pr)}`);
        await sleep(300);
        if ((await playing()) === p0) bad.push('apretar el atajo no cambió la música');
        if (p0 === false) { await sys('hotkey_press', { combo: 'ctrl+alt+p' }); await sleep(200); }
        try { await sys('hotkeys_set', { action: 'show', combo: 'ctrl+alt+p' }); bad.push('dejó dos acciones en la misma combinación'); } catch (e) { if (!/Reproducir o pausar/.test(e.message)) bad.push(`conflicto: ${e.message}`); }
        try { await sys('hotkeys_set', { action: 'show', combo: 'g' }); bad.push('aceptó una letra sola'); } catch { /* refused, with why */ }
        await sys('hotkeys_pause', { paused: true });
        if (reg().length) bad.push(`grabando siguen tomadas: ${reg()}`);
        await sys('hotkeys_pause', { paused: false });
        if (!reg().includes('ctrl+alt+KeyP')) bad.push('después de grabar no volvieron');
        r = await sys('hotkeys_set', { action: 'toggle', combo: '' });
        if (r.list.find((a) => a.id === 'toggle').state !== 'none' || reg().includes('ctrl+alt+KeyP')) bad.push('«Sin atajo» no la soltó');
        if (readJson(path.join(sysHome, 'hotkeys.json')).toggle !== '') bad.push('hotkeys.json no es el de siempre');
        return bad.join(' · ');
      });
      await check('C355/C9/C10 nativo: cerrar sonando la esconde en la bandeja; «Abrir Bakin» la trae igual (misma vista, misma cola, sonando), sin el primer plano', async () => {
        const bad = [];
        await sys('hotkeys_set', { action: 'toggle', combo: 'ctrl+alt+p' });
        if (!(await playing())) await sys('hotkey_press', { combo: 'ctrl+alt+p' });
        await sleep(200);
        if (!(await playing())) return 'no se pudo poner música';
        // C10: the page, the queue and the list as they were (no reload)
        const was = (await native.state()).published?.music ?? {};
        const pick = (m) => JSON.stringify({ title: m.title, id: m.player?.id, count: m.player?.count, pos: m.player?.pos, reads: m.reads });
        await sys('window_close');
        await sleep(700);
        if (probe.proc.exitCode !== null) return 'cerrar terminó Bakin';
        if (await shown()) bad.push('la ventana sigue a la vista');
        if (!(await playing())) bad.push('la música se cortó');
        await sleep(1500);  // a while in the tray
        await sys('tray_click', { item: 'open' });
        await sleep(300);
        if (!(await shown())) bad.push('«Abrir Bakin» no la trajo');
        if (!(await playing())) bad.push('al volver la música estaba en pausa (0.12.1)');
        const now = (await native.state()).published?.music ?? {};
        // the same song (it may have moved on by itself: then the next one of the same queue)
        if (now.title !== was.title || now.player?.count !== was.player?.count || now.reads !== was.reads) bad.push(`al volver cambió: ${pick(was)} → ${pick(now)}`);
        const fg = await neverForeground();
        if (fg) bad.push(fg);
        return bad.join(' · ');
      });
      await check('C1007 nativo: doble clic en el ícono con Bakin en la bandeja la muestra de verdad (IsWindowVisible) y el Bakin del usuario la muestra antes de activarla', async () => {
        const bad = [];
        if (!(await playing())) await sys('hotkey_press', { combo: 'ctrl+alt+p' });
        await sleep(200);
        if (!(await playing())) return 'no se pudo poner música';
        // read while it draws (a hidden window answers no /state)
        const before = (await native.state()).published?.system_shown?.count ?? 0;
        await sys('window_close');  // still playing: to the tray
        await sleep(600);
        if (await shown()) return 'cerrar no la escondió';
        const r = await sys('tray_icon_double_click');
        if (r.opens !== 2) bad.push(`un doble clic abre ${r.opens} veces (2: los dos «soltar»)`);
        await sleep(400);
        if (!(await shown())) bad.push('el doble clic no la mostró');
        const st = (await native.state()).published?.system_shown;
        if ((st?.count ?? 0) - before !== 2) bad.push(`se mostró ${(st?.count ?? 0) - before} veces`);
        if (st?.gesture !== 'Tray') bad.push(`gesto: ${st?.gesture}`);
        if (JSON.stringify(st?.user_steps) !== '["Show","Activate"]') bad.push(`el Bakin del usuario haría ${JSON.stringify(st?.user_steps)} (mostrar primero: GPUI solo no muestra una ventana escondida)`);
        const fg = await neverForeground();
        if (fg) bad.push(fg);
        return bad.join(' · ');
      });
      await check('C63 nativo: los atajos de toda la ventana: siete acciones, «Modo gaming» Ctrl+Shift+G por defecto y una copia de prueba nunca toma las teclas de Windows', async () => {
        const bad = [];
        const l = await sys('hotkeys_get');
        const ids = l.map((a) => a.id);
        for (const id of ['gaming', 'mini', 'toggle', 'next', 'prev', 'wallpaper', 'show']) if (!ids.includes(id)) bad.push(`falta ${id}`);
        if (l.length !== 7) bad.push(`${l.length} acciones (7): ${ids.join(',')}`);
        const g = l.find((a) => a.id === 'gaming');
        if (!/ctrl\+shift\+(Key)?G/i.test(g?.default ?? '')) bad.push(`«Modo gaming» con ${g?.default} por defecto`);
        if ((await sys('app_info')).registrar !== 'fake') bad.push('la copia de prueba registra atajos de verdad');
        return bad.join(' · ');
      });
      await check('C354 nativo: abrir Bakin otra vez trae la que ya corre (una sola por carpeta de datos)', async () => {
        const bad = [];
        await sys('window_close');  // still playing: to the tray
        await sleep(500);
        const second = spawn(exe, [], { env: { ...process.env, BAKIN_HOME: sysHome, BAKIN_PROBE: '1', ...sysEnv }, stdio: 'ignore' });
        for (let i = 0; i < 100 && second.exitCode === null; i++) await sleep(100);
        if (second.exitCode === null) { second.kill(); bad.push('la segunda no se cerró'); }
        await sleep(300);
        if (!(await shown())) bad.push('la primera no se mostró');
        const st = (await native.state()).published?.system_shown;
        if (st?.gesture !== 'SecondInstance') bad.push(`gesto: ${st?.gesture}`);
        if (JSON.stringify(st?.user_steps) !== '["Show","Activate"]') bad.push(`C1007: el Bakin del usuario haría ${JSON.stringify(st?.user_steps)}`);
        return bad.join(' · ');
      });
      await check('C356 nativo: «Iniciar con Windows» dice la verdad (Administrador de tareas, otro Bakin)', async () => {
        const bad = [];
        const al = path.join(sysHome, 'autolaunch.json');
        let s = await sys('autolaunch_get');
        if (s.status !== 'off') bad.push(`al empezar: ${s.status}`);
        s = await sys('autolaunch_set', { on: true });
        if (s.status !== 'on' || !readJson(al).value.includes(exe)) bad.push(`activar: ${JSON.stringify(s)}`);
        fs.writeFileSync(al, JSON.stringify({ ...readJson(al), approved: false }));
        s = await sys('autolaunch_get');
        if (s.status !== 'disabled_by_windows' || !s.on || !/Administrador de tareas/.test(s.note)) bad.push(`desactivado en Windows: ${JSON.stringify(s)}`);
        s = await sys('autolaunch_set', { on: true });
        if (s.status !== 'on') bad.push('volver a activarlo no lo aprobó');
        const other = `"${process.execPath}" --background`;
        fs.writeFileSync(al, JSON.stringify({ value: other, approved: true }));
        s = await sys('autolaunch_get');
        if (s.status !== 'elsewhere' || !s.note) bad.push(`otro Bakin: ${JSON.stringify(s)}`);
        if (readJson(al).value !== other) bad.push('cambió solo la entrada de otro Bakin');
        return bad.join(' · ');
      });
      await check('C359 nativo: una copia sin BAKIN_UPDATE_URL no busca actualizaciones; los ajustes se guardan', async () => {
        const bad = [];
        const s = await sys('update_check_wait');
        if (s.state !== 'failed' || !/BAKIN_UPDATE_URL/.test(s.message)) bad.push(`buscar: ${JSON.stringify(s)}`);
        if (s.current === undefined) bad.push('no dice la versión');
        try { await sys('update_install'); bad.push('instaló sin nada listo'); } catch (e) { if (!/No hay ninguna/.test(e.message)) bad.push(e.message); }
        const t = await sys('update_settings', { at_quit: true, auto: false });
        if (!t.at_quit || t.auto) bad.push(`ajustes: ${JSON.stringify(t)}`);
        const saved = readJson(path.join(sysHome, 'updates', 'state.json'));
        if (!saved.at_quit || saved.auto) bad.push('no quedaron guardados');
        return bad.join(' · ');
      });
      await check('nativo: sin pánicos ni errores (sistema)', noProblems);
      // the entry points at a Bakin that's gone (moved or deleted): the next start fixes it
      fs.writeFileSync(path.join(sysHome, 'autolaunch.json'), JSON.stringify({ value: `"${path.join(work, 'gone', 'bakin.exe')}" --background`, approved: true }));
      await check('C350 nativo: «Salir de Bakin» termina Bakin y se lleva el ícono', async () => {
        const proc = probe.proc;
        await sys('tray_click', { item: 'quit' }).catch(() => {});
        for (let i = 0; i < 50 && proc.exitCode === null; i++) await sleep(100);
        return proc.exitCode === null ? 'siguió abierto' : '';
      });
      // with -Only skipping C350 the first copy is still open: the second launch would hand itself
      // to it and leave at once (code 0, the single instance working), so it goes first
      if (probe?.proc.exitCode === null) await close();
      probe = null;
      await open('sys', ['--background'], sysEnv);
      if (probe) {
        await check('C358 nativo: arrancado con Windows (--background) queda en la bandeja, sin ventana', async () => {
          const bad = [];
          const info = await sys('app_info');
          if (!info.background || info.window_shown || !info.tray) bad.push(JSON.stringify(info));
          await sys('tray_click', { item: 'open' });
          await sleep(300);
          if (!(await shown())) bad.push('«Abrir Bakin» no la mostró');
          return bad.join(' · ');
        });
        await check('C357 nativo: Bakin movido o borrado: «Iniciar con Windows» apunta solo a este', async () => {
          const s = await sys('autolaunch_get');
          const v = readJson(path.join(sysHome, 'autolaunch.json')).value;
          return s.status === 'on' && v.includes(exe) ? '' : `${JSON.stringify(s)} → ${v}`;
        });
        await close();
      }
    }
    // ---- QA C1011–C1013 (the user, α1.0.0·10): Configuración › General › «Al cerrar la ventana»
    // (to the tray by default, only while music plays, or quit), a quit by the ✕ that leaves no
    // «Invalid window handle» in the log, and the window shown and hidden from the tray, the mini
    // and the shortcuts with nothing re-entering GPUI («RefCell already borrowed»). Its own copy:
    // two of the checks end Bakin.
    {
      const clHome = path.join(work, 'home-close');
      const clLog = () => { try { return fs.readFileSync(path.join(clHome, 'logs', 'shell.log'), 'utf8'); } catch { return ''; } };
      const teardown = (log) => log.split('\n').filter((l) => /Invalid window handle|window placement|already borrowed|panic/.test(l));
      const settings = async () => (await native.state()).published?.settings ?? {};
      const pick = async (v) => {
        if (!(await native.state()).dialogs.includes('settings')) await native.invoke('btn-settings');
        await native.invoke('set-nav-general');
        await native.invoke('close-action');
        await native.invoke(`close-action-opt-${v}`);
        await native.keys('escape');
      };
      const ends = async (proc) => { for (let i = 0; i < 60 && proc.exitCode === null; i++) await sleep(100); return proc.exitCode !== null; };
      const until = async (f, ms = 4000) => { for (let i = 0; i < ms / 100; i++) { const v = await f(); if (v) return v; await sleep(100); } return null; };
      // C1016: the gaming question was answered once already (the shortcut goes straight to it)
      fs.mkdirSync(clHome, { recursive: true });
      fs.writeFileSync(path.join(clHome, 'ui-state.json'), JSON.stringify({ values: { 'mini.through-told': '1' } }));
      await open('close', []);
      if (probe) {
        await native.resize(1280, 840);
        if ((await native.state()).dialogs.includes('welcome')) await native.invoke('welcome-skip').catch(() => {});
        await check('C1011 nativo: «Al cerrar la ventana» en General: tres opciones, «Ir a la bandeja» de entrada (también sin música) y cada una hace lo que dice', async () => {
          const bad = [];
          await native.invoke('btn-settings');
          await native.invoke('set-nav-general');
          const t = await native.tree();
          if (node(t, 'bg-keep')) bad.push('sigue el viejo «Seguir con la ventana cerrada»');
          if (node(t, 'close-action-label')?.label !== 'Al cerrar la ventana') bad.push(`rótulo: ${node(t, 'close-action-label')?.label}`);
          if ((await settings()).close !== 'tray') bad.push(`de entrada: ${(await settings()).close}`);
          if (!/bandeja/.test(node(t, 'close-action-hint')?.label ?? '')) bad.push(`ayuda: ${node(t, 'close-action-hint')?.label}`);
          await native.invoke('close-action');
          const opts = (await native.tree()).nodes.filter((n) => /^close-action-opt-/.test(n.id)).map((n) => `${n.id.slice(17)}=${n.label}`);
          if (opts.join('|') !== 'tray=Ir a la bandeja|music=Solo si suena música|quit=Cerrar Bakin') bad.push(`opciones: ${opts.join(' | ')}`);
          await native.keys('escape');
          await native.keys('escape');
          // nothing plays: «Ir a la bandeja» still keeps Bakin, in the tray
          if (await playing()) await sys('hotkey_press', { combo: 'ctrl+alt+p' }).catch(() => {});
          await sys('window_close');
          await sleep(600);
          if (probe.proc.exitCode !== null) return [...bad, 'sin música, cerrar terminó Bakin'].join(' · ');
          if (await shown()) bad.push('la ventana siguió a la vista');
          await sys('tray_click', { item: 'open' });
          await sleep(400);
          if (!(await shown())) bad.push('«Abrir Bakin» no la trajo');
          // «Solo si suena música», with music: to the tray
          await pick('music');
          if ((await settings()).close !== 'music') bad.push(`no quedó «Solo si suena música»: ${(await settings()).close}`);
          await native.invoke('mv-songs');
          await native.invoke('mus-play').catch(() => {});
          await sleep(300);
          if (!(await playing())) bad.push('no se pudo poner música');
          await sys('window_close');
          await sleep(600);
          if (probe.proc.exitCode !== null) return [...bad, 'sonando, «Solo si suena música» terminó Bakin'].join(' · ');
          if (await shown()) bad.push('sonando, la ventana siguió a la vista');
          await sys('tray_click', { item: 'open' });
          await sleep(400);
          return bad.join(' · ');
        });
        await check('C1013 nativo: mostrar y esconder la ventana (bandeja, mini, ✕, atajos) nunca vuelve a entrar en GPUI ni tira errores', async () => {
          const bad = [];
          for (let k = 0; k < 3; k++) {
            await call('POST', '/invoke', { id: 'player-mini', frame: false }).catch(() => {});
            await sleep(500);
            await sys('mini_action', { name: 'Expand' }).catch(() => {});
            await sleep(500);
            await sys('window_close');
            await sleep(400);
            await sys('tray_icon_double_click');
            await sleep(500);
            await sys('hotkeys_set', { action: 'show', combo: 'ctrl+alt+KeyB' });
            await sys('window_close');
            await sleep(300);
            await sys('hotkey_press', { combo: 'ctrl+alt+b' });
            await sleep(500);
            if (probe.proc.exitCode !== null) return `Bakin se cerró en la vuelta ${k + 1}: ${teardown(clLog()).slice(0, 2).join(' | ')}`;
          }
          if (!(await shown())) bad.push('al final la ventana no está a la vista');
          const lines = teardown(clLog());
          if (lines.length) bad.push(`el registro: ${lines.slice(0, 3).join(' | ')}`);
          const p = (await native.state()).problems.filter((x) => /borrow|window handle/i.test(x));
          if (p.length) bad.push(`la sonda: ${p.slice(0, 3).join(' | ')}`);
          return bad.join(' · ');
        });
        await check('C1016 nativo: el atajo «Modo gaming» (Ctrl+Shift+G) y «Salir del modo gaming» de la bandeja no cierran Bakin', async () => {
          // it ended Bakin on every press (the mini's view updated twice at once, a panic)
          const bad = [];
          const mini = () => sys('mini_state');
          const alive = () => probe.proc.exitCode === null;
          await sys('hotkey_press', { combo: 'ctrl+shift+g' });
          let m = await until(async () => { const x = await mini(); return x.open && x.through ? x : null; }, 3000);
          if (!alive()) return 'Ctrl+Shift+G cerró Bakin';
          if (!m) bad.push(`no quedó en modo gaming: ${JSON.stringify(await mini())}`);
          await sys('hotkey_press', { combo: 'ctrl+shift+g' });
          m = await until(async () => { const x = await mini(); return x.open && !x.through ? x : null; }, 3000);
          if (!alive()) return 'el segundo Ctrl+Shift+G cerró Bakin';
          if (!m) bad.push(`otra vez no devolvió los clics: ${JSON.stringify(await mini())}`);
          await sys('hotkey_press', { combo: 'ctrl+shift+g' });
          await until(async () => (await mini()).through, 3000);
          await sys('tray_click', { item: 'mini_mouse' });
          m = await until(async () => { const x = await mini(); return !x.through ? x : null; }, 3000);
          if (!alive()) return '«Salir del modo gaming» cerró Bakin';
          if (!m) bad.push(`«Salir del modo gaming» no devolvió los clics: ${JSON.stringify(await mini())}`);
          await sys('mini_action', { name: 'Expand' }).catch(() => {});
          if (!(await until(async () => { const x = await mini(); return !x.open && x.window_shown; }, 3000))) bad.push(`la ventana no volvió: ${JSON.stringify(await mini())}`);
          return bad.join(' · ');
        });
        await check('nativo: sin pánicos ni errores (cerrar la ventana)', noProblems);
        await check('C1011/C1012 nativo: «Solo si suena música» sin música, y «Cerrar Bakin» sonando, terminan Bakin limpio (sin «Invalid window handle»)', async () => {
          const bad = [];
          // paused, «Solo si suena música»: the ✕ ends it
          if (await playing()) await native.invoke('player-play').catch(() => {});
          await sleep(300);
          if (await playing()) return 'no se pudo pausar';
          const proc = probe.proc;
          await sys('window_close');
          if (!(await ends(proc))) { bad.push('en pausa, «Solo si suena música» no terminó Bakin'); await close(); }
          let lines = teardown(clLog());
          if (lines.length) bad.push(`al cerrar: ${lines.slice(0, 3).join(' | ')}`);
          probe = null;
          // again, the choice kept: «Cerrar Bakin» ends it even with music
          await open('close', []);
          if (!probe) return [...bad, 'no volvió a abrir'].join(' · ');
          if ((await native.state()).dialogs.includes('welcome')) await native.invoke('welcome-skip').catch(() => {});
          await native.invoke('btn-settings');
          await native.invoke('set-nav-general');
          if ((await settings()).close !== 'music') bad.push(`no se guardó: ${(await settings()).close}`);
          await native.keys('escape');
          await pick('quit');
          await native.invoke('mv-songs');
          await native.invoke('mus-play').catch(() => {});
          await sleep(300);
          if (!(await playing())) bad.push('no se pudo poner música');
          const before = clLog().length;
          const p2 = probe.proc;
          await sys('window_close');
          if (!(await ends(p2))) { bad.push('sonando, «Cerrar Bakin» no terminó Bakin'); await close(); }
          lines = teardown(clLog().slice(before));
          if (lines.length) bad.push(`al cerrar: ${lines.slice(0, 3).join(' | ')}`);
          probe = null;
          return bad.join(' · ');
        });
        if (probe) await close();
      }
    }
    // ---- C43 (B3): the engine on demand, in a copy with the queue in Rust (it has the engine) whose
    // engine goes after 2.5 s without calls instead of a minute (BAKIN_ENGINE_IDLE_MS)
    await open('engine', [], { BAKIN_QUEUE: 'rust', BAKIN_ENGINE_IDLE_MS: '2500' });
    if (probe && probe.name === 'engine') {
      await native.resize(1280, 840);
      try { await native.invoke('mv-songs'); await native.invoke('mus-play'); } catch { /* checked below */ }
      await check('C43 nativo: el motor solo cuando hace falta: con la ventana en la bandeja y nada por bajar se va (la música sigue) y la próxima llamada lo despierta', async () => {
        const bad = [];
        const kids = () => execFileSync('powershell', ['-NoProfile', '-Command', `(Get-CimInstance Win32_Process -Filter "ParentProcessId=${probe.proc.pid}" | Where-Object { $_.Name -like 'python*' -or $_.Name -like 'bakin-catalog*' -or $_.Name -like 'bakin-engine*' }).ProcessId`], { encoding: 'utf8' }).split(/\s+/).filter(Boolean);
        const txt = path.join(work, 'motor-C43.csv');
        fs.writeFileSync(txt, 'Tema,Artista\nUno,Alguien\n');
        const wake = async () => { try { return await native.engine('read_text_file', { path: txt }); } catch (e) { return { error: String(e) }; } };
        let r = await wake();
        if (!kids().length) bad.push(`el motor no arrancó con una llamada: ${JSON.stringify(r).slice(0, 120)}`);
        // music on: closing the window keeps Bakin in the tray
        if (!(await playing())) { await native.invoke('mus-play').catch(() => {}); await sleep(300); }
        if (!(await playing())) return [...bad, 'no se pudo poner música'].join(' · ');
        await sys('window_close');
        await sleep(300);
        let gone = false;
        for (let i = 0; i < 40 && !gone; i++) { await sleep(250); gone = !kids().length; }
        if (!gone) bad.push('con la ventana cerrada y sin llamadas el motor no se fue');
        if (!(await playing())) bad.push('la música se cortó con el motor');
        if (probe.proc.exitCode !== null) bad.push('Bakin se cerró');
        await sys('tray_click', { item: 'open' });
        await sleep(300);
        r = await wake();
        if (!kids().length) bad.push(`no despertó: ${JSON.stringify(r).slice(0, 120)}`);
        fs.rmSync(txt, { force: true });
        return bad.join(' · ');
      });
      await check('nativo: sin pánicos ni errores (motor a demanda)', noProblems);
      await close();
    }

    // ---- β part 2 (QA C390–C399): the wallpaper rotation, the mini, notifications, Novedades, the
    // update's pill and the extension's host, inside the main binary. Two dry monitors; photos
    // generated here; a loopback feed with an installer-only version; whatever would touch the
    // user's Windows (wallpaper, AUMID, native-messaging keys) is a fake under BAKIN_HOME and the
    // real keys are compared before and after (never printed).
    {
      const zlib = await import('node:zlib');
      const http = await import('node:http');
      const crcTable = Array.from({ length: 256 }, (_, n) => { let c = n; for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1; return c >>> 0; });
      const crc = (b) => { let c = 0xffffffff; for (const x of b) c = crcTable[(c ^ x) & 0xff] ^ (c >>> 8); return (c ^ 0xffffffff) >>> 0; };
      const chunk = (type, data) => { const len = Buffer.alloc(4); len.writeUInt32BE(data.length); const td = Buffer.concat([Buffer.from(type), data]); const c = Buffer.alloc(4); c.writeUInt32BE(crc(td)); return Buffer.concat([len, td, c]); };
      const png = (file, w, h, [r, g, b]) => {
        const ihdr = Buffer.alloc(13); ihdr.writeUInt32BE(w, 0); ihdr.writeUInt32BE(h, 4); ihdr[8] = 8; ihdr[9] = 2;
        const raw = Buffer.alloc((w * 3 + 1) * h); for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) raw.set([r, g, b], y * (w * 3 + 1) + 1 + x * 3);
        fs.writeFileSync(file, Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk('IHDR', ihdr), chunk('IDAT', zlib.deflateSync(raw)), chunk('IEND', Buffer.alloc(0))]));
      };
      const until = async (f, ms = 4000) => { for (let i = 0; i < ms / 100; i++) { const v = await f(); if (v) return v; await sleep(100); } return null; };
      const b2Home = path.join(work, 'home-beta2');
      const photos = path.join(work, 'beta2-photos');
      fs.rmSync(b2Home, { recursive: true, force: true });
      fs.mkdirSync(photos, { recursive: true });
      for (let i = 0; i < 4; i++) png(path.join(photos, `w${i}.png`), 64, 36, [40 * i, 90, 160]);
      png(path.join(photos, 'tall.png'), 36, 64, [200, 60, 60]);
      const feed = http.createServer((req, res) => { res.setHeader('content-type', 'application/json'); res.end(JSON.stringify({ version: '9.9.9', notes: 'Una prueba', platforms: { 'windows-x86_64': { url: 'http://127.0.0.1/x.exe', signature: 'x' } } })); });
      await new Promise((r) => feed.listen(0, '127.0.0.1', r));
      const realHosts = () => ps(`
        $k = 'Software\\Google\\Chrome\\NativeMessagingHosts\\dev.bakin.cookies','Software\\BraveSoftware\\Brave-Browser\\NativeMessagingHosts\\dev.bakin.cookies','Software\\Microsoft\\Edge\\NativeMessagingHosts\\dev.bakin.cookies','Software\\Mozilla\\NativeMessagingHosts\\dev.bakin.cookies','Software\\Classes\\AppUserModelId\\dev.bakin.desktop'
        ($k | ForEach-Object { (Get-ItemProperty "HKCU:\\$_" -ErrorAction SilentlyContinue | ConvertTo-Json -Compress) }) -join '|'`);
      const hostsBefore = realHosts();
      const b2Env = { BAKIN_DRY_MONITORS: '1920x1080,1080x1920', BAKIN_UPDATE_URL: `http://127.0.0.1:${feed.address().port}/latest.json` };
      // Novedades: as after an update from 0.24.0
      await open('beta2', ['--updated-from', '0.24.0'], b2Env);
      if (probe) {
        const b2 = (f) => path.join(b2Home, f);
        const readList = (f) => { try { return fs.readFileSync(b2(f), 'utf8').trim().split('\n').filter(Boolean).map((l) => JSON.parse(l)); } catch { return []; } };
        const dialogs = async () => (await native.state()).dialogs;
        const dry = () => { try { return readJson(b2('wallpaper-dry.json')); } catch { return []; } };
        const setRot = (mut) => { let c = {}; try { c = readJson(b2('wallpapers.json')); } catch { /* none yet */ } mut(c); fs.writeFileSync(b2('wallpapers.json'), JSON.stringify(c, null, 2)); };
        await native.resize(1280, 840);
        await check('C397 nativo: Novedades abre sola después de actualizar, una vez, y el número de versión la vuelve a abrir', async () => {
          const bad = [];
          if (!(await dialogs()).includes('news-dialog')) return `no abrió: ${JSON.stringify(await dialogs())}`;
          const t = await native.tree();
          if (!t.nodes.some((n) => /^news-v-/.test(n.id) && /^\d+\.\d+/.test(n.text ?? ''))) bad.push('no dice qué versión trae');
          await native.keys('escape');
          if ((await dialogs()).includes('news-dialog')) bad.push('Esc no la cierra');
          const seen = await until(async () => { try { return fs.readFileSync(b2('ui-state.json'), 'utf8').includes('news.seen'); } catch { return false; } });
          if (!seen) bad.push('no recuerda que se vio');
          await native.invoke('btn-version');
          if (!(await dialogs()).includes('news-dialog')) bad.push('la versión no la abre');
          await native.invoke('news-close');
          return bad.join(' · ');
        });
        await check('C392 nativo: una copia de prueba nunca cambia el fondo, ni registra el AUMID ni la extensión de verdad', async () => {
          const bad = [];
          const a = await sys('aumid');
          if (a.real !== false || a.aumid !== 'dev.bakin.desktop') bad.push(`AUMID: ${JSON.stringify(a)}`);
          const r = await sys('wallpaper_rotation_get');
          if (!r.dry || r.monitors.length !== 2) bad.push(`monitores: ${JSON.stringify(r)}`);
          if (fs.existsSync(b2('native-host'))) bad.push('registró la extensión al arrancar');
          return bad.join(' · ');
        });
        await check('C390 nativo: un monitor que empieza a rotar muestra su primera foto ya; «Siguiente» y «Volver al anterior»', async () => {
          const bad = [];
          setRot((c) => { c.monitors = { '1920x1080': { on: true, source: { kind: 'folder', label: 'Prueba', folders: [photos], metas: [] }, every_min: 60, order: 'ordered', fit: true, daynight: false, cover: false, last_at: 0, history: [] } }; c.mine = 'se queda'; });
          let s = await sys('wallpaper_sync', { wait: true });
          if (JSON.stringify(s.changed) !== '["1920x1080"]') bad.push(`al activarla: ${JSON.stringify(s)}`);
          if (!/w0\.png$/.test(dry().at(-1)?.path ?? '')) bad.push(`primera foto: ${JSON.stringify(dry().at(-1))}`);
          const tray = (await native.state()).published?.tray;
          const item = (id) => tray?.items.find((i) => i.id === id);
          if (!item('wp_next')?.enabled || !item('wp_pause')?.enabled) bad.push(`bandeja: ${JSON.stringify(tray?.items)}`);
          await sys('tray_click', { item: 'wp_next' });
          await until(async () => /w1\.png$/.test(dry().at(-1)?.path ?? ''));
          if (!/w1\.png$/.test(dry().at(-1)?.path ?? '')) bad.push(`«Siguiente fondo»: ${dry().at(-1)?.path}`);
          s = await sys('wallpaper_back', { key: '1920x1080' });
          if (!/w0\.png$/.test(s.path ?? '')) bad.push(`«Volver al anterior»: ${JSON.stringify(s)}`);
          if (dry().some((d) => /tall\.png$/.test(d.path))) bad.push('puso una foto vertical en el monitor horizontal');
          if (readJson(b2('wallpapers.json')).mine !== 'se queda') bad.push('borró una clave que no conoce');
          return bad.join(' · ');
        });
        await check('C393 nativo: pausar la rotación desde la bandeja; Configuración › Fondos dice cómo está cada monitor', async () => {
          const bad = [];
          await sys('tray_click', { item: 'wp_pause' });
          await until(async () => readJson(b2('wallpapers.json')).paused === true, 3000);
          if (readJson(b2('wallpapers.json')).paused !== true) bad.push('no quedó en pausa');
          const tray = (await native.state()).published?.tray;
          if (tray?.items.find((i) => i.id === 'wp_pause')?.text !== 'Reanudar la rotación de fondos') bad.push(`texto: ${JSON.stringify(tray?.items)}`);
          const n = dry().length;
          setRot((c) => { c.monitors['1920x1080'].last_at = 0; });
          await sys('wallpaper_sync', { wait: true });
          if (dry().length !== n) bad.push('en pausa cambió el fondo');
          await sys('wallpaper_pause', { paused: false });
          await native.invoke('btn-settings');
          await native.invoke('set-nav-wallpapers');
          const t = await native.tree();
          for (const id of ['wp-next-0', 'wp-back-0']) if (!node(t, id)) bad.push(`falta ${id}`);
          const before = dry().length;
          await native.invoke('wp-next-0');
          await until(async () => dry().length > before);
          if (dry().length <= before) bad.push('«Siguiente fondo» de Configuración no cambió nada');
          await native.keys('escape');
          return bad.join(' · ');
        });
        await check('C391 nativo: un fondo puesto desde Windows gana: el monitor deja de rotar y se avisa (sin Bakin a la vista, en notifications.jsonl)', async () => {
          const bad = [];
          await sys('window_close');
          await sleep(400);
          fs.writeFileSync(b2('wallpaper-dry-now.json'), JSON.stringify({ 1: 'D:\\Fotos\\mio.jpg' }));
          setRot((c) => { c.monitors['1920x1080'].last_at = 0; });
          const s = await sys('wallpaper_sync', { wait: true });
          if (JSON.stringify(s.stopped) !== '["1920x1080"]') bad.push(`no se detuvo: ${JSON.stringify(s)}`);
          const rot = readJson(b2('wallpapers.json')).monitors['1920x1080'];
          if (rot.on !== false || rot.stopped !== 'outside') bad.push(`archivo: ${JSON.stringify({ on: rot.on, stopped: rot.stopped })}`);
          const told = readList('notifications.jsonl');
          if (!told.some((n) => /Windows/.test(n.body) && n.aumid === 'dev.bakin.desktop')) bad.push(`aviso: ${JSON.stringify(told)}`);
          fs.unlinkSync(b2('wallpaper-dry-now.json'));
          await sys('tray_click', { item: 'open' });
          await sleep(300);
          return bad.join(' · ');
        });
        await check('C396 nativo: los avisos de Windows respetan «Avisos de Windows» y, a la vista, van a la ventana', async () => {
          const bad = [];
          // turned on again after C391's stop: it rotates (and keeps Bakin in the tray when closed)
          setRot((c) => { c.monitors['1920x1080'].on = true; });
          const again = await sys('wallpaper_sync', { wait: true });
          if (JSON.stringify(again.changed) !== '["1920x1080"]') bad.push(`activarla de nuevo: ${JSON.stringify(again)}`);
          const n = readList('notifications.jsonl').length;
          await sys('window_close');
          await sleep(300);
          const st = readJson(b2('ui-state.json'));
          const withNotify = (v) => JSON.stringify({ ...st, values: { ...(st.values ?? {}), notify: v } });
          fs.writeFileSync(b2('ui-state.json'), withNotify('off'));
          await sys('tell', { text: 'apagado' });
          if (readList('notifications.jsonl').length !== n) bad.push('avisó con «Avisos de Windows» apagado');
          fs.writeFileSync(b2('ui-state.json'), withNotify('on'));
          await sys('tell', { text: 'prendido' });
          if (readList('notifications.jsonl').at(-1)?.body !== 'prendido') bad.push('no avisó con la ventana escondida');
          const notes = await sys('notices');
          if (!notes.includes('prendido')) bad.push('la ventana no lo guarda para cuando vuelva');
          await sys('tray_click', { item: 'open' });
          await sleep(300);
          return bad.join(' · ');
        });
        await check('C488 nativo: un clic en un aviso de Windows abre Bakin (bakin://show por protocolo: la segunda instancia muestra la ventana, sin robar el foco)', async () => {
          const bad = [];
          await sys('window_close');
          await sleep(300);
          await sys('tell', { text: 'clic' });
          const toast = readList('notifications.jsonl').at(-1);
          const launch = /<toast launch="([^"]+)" activationType="protocol">/.exec(toast?.xml ?? '')?.[1];
          if (launch !== 'bakin://show') return `el aviso no abre Bakin al hacer clic: ${toast?.xml}`;
          if ((await sys('mini_state')).window_shown) bad.push('la ventana no se escondió');
          // what Windows runs on the click: Bakin with the toast's launch (HKCU\Software\Classes\bakin)
          const { BAKIN_PROBE, ...env } = process.env;
          const second = spawn(exe, [launch], { env: { ...env, BAKIN_HOME: b2Home, BAKIN_MUTE: '1' }, stdio: 'ignore' });
          const gone = await until(async () => second.exitCode !== null, 10000);
          if (!gone) { second.kill(); bad.push('la segunda instancia no se fue'); }
          const shown = await until(async () => (await sys('mini_state')).window_shown, 5000);
          if (!shown) bad.push('la ventana no volvió');
          if (probe.proc.exitCode !== null) bad.push('Bakin se cerró');
          const fg = await neverForeground();
          if (fg) bad.push(fg);
          return bad.join(' · ');
        });
        await check('C395 nativo: «Modo mínimo» de la bandeja abre el mini con la música de la ventana; otra vez vuelve', async () => {
          const bad = [];
          await sys('tray_click', { item: 'mini' });
          await until(async () => (await sys('mini_state')).open, 3000);
          // the big window's hide is posted (C1013): it goes on the next turn of its message loop
          let m = (await until(async () => { const x = await sys('mini_state'); return x.open && !x.window_shown ? x : null; }, 3000)) ?? await sys('mini_state');
          if (!m.open) return 'no abrió el mini';
          if (m.window_shown) bad.push('la ventana grande siguió a la vista');
          if (m.playback !== 'window') bad.push(`el mini no usa el reproductor de la ventana: ${m.playback}`);
          await sys('tray_click', { item: 'mini' });
          await until(async () => !(await sys('mini_state')).open, 3000);
          m = await sys('mini_state');
          if (m.open || !m.window_shown) bad.push(`al volver: ${JSON.stringify(m)}`);
          if (!(await native.state()).published?.mini) bad.push('el mini no publicó su estado');
          const fg = await neverForeground();
          if (fg) bad.push(fg);
          return bad.join(' · ');
        });
        await check('C1000 nativo: el ⧉ de la barra del reproductor abre el mini (no «llega en una etapa próxima»); otra vez vuelve', async () => {
          const bad = [];
          const toasts = async () => (await native.state()).published?.music?.toasts ?? [];
          const later = async () => (await toasts()).filter((x) => /etapa próxima|later stage/.test(x));
          // the player's ⧉ shows with a song; its click hides the window, so the probe answers
          // without waiting for a drawn frame (`frame: false`)
          const pressMini = () => call('POST', '/invoke', { id: 'player-mini', frame: false });
          if (!node(await native.tree(), 'player-mini')) { await native.invoke('mv-songs'); await native.invoke('mus-play'); }
          if (!(await until(async () => (node(await native.tree(), 'player-mini') ? true : null)))) return 'sin el ⧉ en la barra';
          // while the window is hidden it draws no frames: only the system layer is asked then
          // (`mini_state`); the window's state (toasts, last action) once it's back
          const back = async () => {
            await sys('mini_action', { name: 'Expand' }).catch(() => {});
            await until(async () => { const x = await sys('mini_state'); return !x.open && x.window_shown; }, 3000);
            return sys('mini_state');
          };
          try {
            await pressMini();
            // the big window's hide is posted (C1013): it goes on the next turn of its message loop
            await until(async () => { const x = await sys('mini_state'); return x.open && !x.window_shown; }, 3000);
            let m = await sys('mini_state');
            if (!m.open) bad.push('el ⧉ no abrió el mini');
            if (m.window_shown) bad.push('la ventana grande siguió a la vista');
            if (m.open && m.playback !== 'window') bad.push(`el mini no usa el reproductor de la ventana: ${m.playback}`);
            // the mini's own ⤢: the window comes back, the mini closes
            m = await back();
            if (m.open || !m.window_shown) bad.push(`al volver con ⤢: ${JSON.stringify(m)}`);
            if ((await later()).length) bad.push(`dijo «${(await later())[0]}»`);
            if ((await native.state()).published?.system_last_action?.action !== 'mini') bad.push('no llegó la acción «mini»');
            // and ⧉ again opens it again (the toggle works more than once)
            await pressMini();
            await until(async () => (await sys('mini_state')).open, 3000);
            if (!(await sys('mini_state')).open) bad.push('el segundo ⧉ no abrió el mini');
            m = await back();
            if (m.open || !m.window_shown) bad.push(`al volver otra vez: ${JSON.stringify(m)}`);
            if ((await later()).length) bad.push('el aviso «llega en una etapa próxima» apareció');
          } finally {
            // never leave the window hidden for the checks after this one
            if ((await sys('mini_state')).open) await back();
          }
          if (probe.proc.exitCode !== null) bad.push('Bakin se cerró');
          const fg = await neverForeground();
          if (fg) bad.push(fg);
          return bad.join(' · ');
        });
        await check('C398 nativo: hay versión nueva: la pastilla arriba y su diálogo dicen qué hacer, sin instalar nada solo', async () => {
          const bad = [];
          const s = await sys('update_check_wait');
          if (s.state !== 'installer_only' || s.version !== '9.9.9') return `buscar: ${JSON.stringify(s)}`;
          const t = await until(async () => { const x = await native.tree(); return node(x, 'btn-update') ? x : null; }, 3000);
          if (!t) return 'no aparece la pastilla';
          await native.invoke('btn-update');
          if (!(await dialogs()).includes('update-dialog')) return `no abrió: ${JSON.stringify(await dialogs())}`;
          const d = await native.tree();
          if (!/instalador/.test(node(d, 'update-message')?.text ?? '')) bad.push(`mensaje: ${node(d, 'update-message')?.text}`);
          // C860: the message wraps inside the dialog (it ended in «…»)
          if (node(d, 'update-message')?.clipped) bad.push('el mensaje del instalador cortado');
          if (node(d, 'update-now')) bad.push('ofrece «Actualizar ahora» sin paquete');
          await native.invoke('update-at-quit');
          if (!readJson(b2(path.join('updates', 'state.json'))).at_quit) bad.push('«Al salir de Bakin» no quedó');
          await native.keys('escape');
          if (probe.proc.exitCode !== null) bad.push('Bakin se cerró');
          return bad.join(' · ');
        });
        await check('C399 nativo: la extensión del navegador: dice a qué Bakin habla y «Usar este Bakin» solo escribe el falso', async () => {
          const bad = [];
          // a toast from C398 over the dialog's buttons takes their clicks (toasts are on top: C80)
          await until(async () => !((await native.state()).published?.music?.toasts ?? []).length, 12000);
          await native.invoke('btn-settings');
          await native.invoke('set-nav-general');
          await native.invoke('btn-extension');
          if (!(await dialogs()).includes('extension-dialog')) return `no abrió: ${JSON.stringify(await dialogs())}`;
          let t = await native.tree();
          if ((await dialogs()).includes('settings')) bad.push('quedaron dos diálogos');
          if (!/todavía no conocen/.test(node(t, 'ext-status')?.label ?? '')) bad.push(`estado: ${node(t, 'ext-status')?.label}`);
          await native.invoke('ext-register');
          t = await native.tree();
          if (!/ya puede hablar/.test(node(t, 'ext-status')?.label ?? '')) bad.push(`después: ${node(t, 'ext-status')?.label}`);
          const reg = readJson(b2(path.join('native-host', 'registered.json')));
          if (reg.keys?.length !== 5 || !reg.exe) bad.push(`falso: ${JSON.stringify(reg)}`);
          const man = readJson(b2(path.join('native-host', 'chromium.json')));
          if (!man.allowed_origins?.[0]?.startsWith('chrome-extension://')) bad.push('manifiesto');
          await native.invoke('ext-close');
          if (realHosts() !== hostsBefore) bad.push('cambió el registro real (extensión o AUMID)');
          return bad.join(' · ');
        });
        // ---- B3: the web smoke's rotation checks with their numbers (QA C45, C48), natively
        const pngWH = (f) => { const b = fs.readFileSync(f); return b.toString('ascii', 1, 4) === 'PNG' ? [b.readUInt32BE(16), b.readUInt32BE(20)] : null; };
        await check('C45 nativo: cada monitor recibe una copia a su forma y su tamaño, en PNG y nunca agrandada; solo su orientación', async () => {
          const bad = [];
          if (!dry().some((d) => /beta2-photos/.test(d.path))) {
            // alone (-Only): turned on here as C390 does
            setRot((c) => { c.monitors = { ...(c.monitors ?? {}), '1920x1080': { on: true, source: { kind: 'folder', label: 'Prueba', folders: [photos], metas: [] }, every_min: 60, order: 'ordered', fit: true, daynight: false, cover: false, last_at: 0, history: [] } }; });
            await sys('wallpaper_sync', { wait: true });
          }
          const mine = dry().filter((d) => /beta2-photos/.test(d.path));
          if (!mine.length) return 'la rotación no puso ningún fondo';
          for (const d of mine) {
            const s = d.shown && fs.existsSync(d.shown) ? pngWH(d.shown) : null;
            // the 64×36 test photos on a 1920×1080 monitor: its shape, at the photo's size
            if (!s || s[0] > 64 || s[1] > 36 || Math.abs(s[0] / s[1] - d.w / d.h) > 0.05) bad.push(`${path.basename(d.path)} → ${JSON.stringify(s)} para ${d.w}×${d.h}`);
          }
          if (mine.some((d) => d.monitor === 1 && /tall\.png$/.test(d.path))) bad.push('una vertical en el monitor horizontal');
          return bad.join(' · ');
        });
        await check('C48 nativo: «De día claros, de noche oscuros» elige por la hora (con nada que sirva, de todas)', async () => {
          const bad = [];
          const dn = path.join(work, 'beta2-daynight');
          fs.mkdirSync(dn, { recursive: true });
          const files = { 'claro-0.png': [240, 240, 230], 'claro-1.png': [250, 230, 240], 'claro-2.png': [230, 250, 250], 'oscuro-0.png': [20, 20, 30], 'oscuro-1.png': [30, 20, 20], 'oscuro-2.png': [10, 30, 20] };
          for (const [n, rgb] of Object.entries(files)) png(path.join(dn, n), 64, 36, rgb);
          // their dominant colours as the library leaves them (imageinfo.json: "path|size|mtime")
          const hex = ([r, g, b]) => [r, g, b].map((x) => x.toString(16).padStart(2, '0')).join('');
          let info = {}; try { info = readJson(b2('imageinfo.json')); } catch { /* none yet */ }
          info.items ??= {};
          for (const [n, rgb] of Object.entries(files)) { const p = path.join(dn, n); const st = fs.statSync(p); info.items[`${p}|${st.size}|${Math.floor(st.mtimeMs / 1000)}`] = { c: hex(rgb) }; }
          fs.writeFileSync(b2('imageinfo.json'), JSON.stringify(info));
          let saved; try { saved = readJson(b2('wallpapers.json')).monitors?.['1920x1080']; } catch { /* none yet */ }
          const day = ((h) => h >= 7 && h < 19)(new Date().getHours());
          setRot((c) => { c.monitors ??= {}; c.monitors['1920x1080'] = { on: true, source: { kind: 'folder', label: 'Día y noche', folders: [dn], metas: [] }, every_min: 60, order: 'random', fit: true, daynight: true, cover: false, last_at: 0, history: [] }; });
          const n0 = dry().length;
          await sys('wallpaper_sync', { wait: true });
          for (let i = 0; i < 2; i++) await sys('wallpaper_next', { key: '1920x1080', wait: true });
          const picked = dry().slice(n0).filter((d) => d.monitor === 1).map((d) => path.basename(d.path));
          if (picked.length < 3) bad.push(`esperaba 3 fondos, hubo ${picked.length}`);
          // by day only the light ones, by night only the dark ones
          const wrong = picked.filter((n) => n.startsWith('claro') !== day);
          if (wrong.length) bad.push(`a las ${new Date().getHours()} h eligió ${picked.join(', ')}`);
          setRot((c) => { if (saved) c.monitors['1920x1080'] = saved; else delete c.monitors['1920x1080']; });
          return bad.join(' · ');
        });
        await check('nativo: sin pánicos ni errores (β parte 2)', noProblems);
        await close();
      }
      feed.close();
    }
  } finally {
    await close();
  }
  await check('C1048 nativo: con la telemetría apagada (por defecto) ninguna copia de toda la corrida midió ni creó logs/perf.jsonl', async () => {
    const bad = [...telemetryOffBad];
    // and on disk, for every copy (also one that closed by itself before being asked)
    for (const e of fs.readdirSync(work, { withFileTypes: true })) {
      if (!e.isDirectory() || !e.name.startsWith('home-') || telemetryOnPurpose.has(e.name.slice(5))) continue;
      const logs = path.join(work, e.name, 'logs');
      const found = fs.existsSync(logs) ? fs.readdirSync(logs).filter((n) => n.startsWith('perf.jsonl')) : [];
      if (found.length && !process.env.BAKIN_TELEMETRY) bad.push(`${e.name}: ${found.join(', ')}`);
    }
    if (!process.env.BAKIN_TELEMETRY && !telemetryOffAsked && !process.env.SMOKE_ONLY) bad.push('no se le preguntó a ninguna copia');
    console.log(`     (C1048: ${telemetryOffAsked} copias preguntadas al cerrar)`);
    return bad.slice(0, 6).join(' · ');
  });

  console.log('\nPresupuestos (packaging/budgets.json, ventana nativa):');
  for (const m of measured) console.log(`  ${m.state.padEnd(5)} ${m.key.padEnd(22)} ${String(m.value).padStart(7)} ${m.unit.padEnd(2)} (máximo ${m.max})`);
  console.log(failures.length ? `\nUI smoke nativo: ${failures.length} falla(s)` : '\nUI smoke nativo: todo bien');
  process.exit(failures.length ? 1 : 0);
}

console.log('usage: node ui-smoke.mjs native <work folder> <bakin.exe with the probe> (the web client is gone: β B3)');
process.exit(2);
