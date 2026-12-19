// Pinta el popup según el último evento de Rust (watch::Event). Un estado visible a la vez
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const pop = document.getElementById('pop');

const icons = {
  phone: '<svg class="i" viewBox="0 0 24 24"><rect x="6" y="2" width="12" height="20" rx="2"/><path d="M11 18h2"/></svg>',
  folder: '<svg class="i" viewBox="0 0 24 24"><path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/></svg>',
  alert: '<svg class="i" viewBox="0 0 24 24"><path d="M12 9v4"/><path d="M12 17h.01"/><circle cx="12" cy="12" r="9"/></svg>',
  check: '<svg class="i" viewBox="0 0 24 24"><path d="M5 12l5 5L20 7"/></svg>',
  refresh: '<svg class="i" viewBox="0 0 24 24"><path d="M20 11a8 8 0 1 0-2.3 5.7"/><path d="M20 5v6h-6"/></svg>',
  power: '<svg class="i" viewBox="0 0 24 24"><path d="M12 3v9"/><path d="M6.3 6.3a8 8 0 1 0 11.4 0"/></svg>',
};

// ---------- Formato es-ES ----------
const num = new Intl.NumberFormat('es-ES', { useGrouping: 'always' });
const n = x => num.format(x);
const esc = s => String(s).replace(/[&<>"]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c]);

function size(bytes) {
  if (bytes === 0) return '0 MB';
  if (bytes < 1e9) return `${n(Math.max(1, Math.round(bytes / 1e6)))} MB`;
  return `${(bytes / 1e9).toLocaleString('es-ES', { minimumFractionDigits: 1, maximumFractionDigits: 1 })} GB`;
}

// "Del 2 al 18 de diciembre", "Del 20 de agosto al 11 de diciembre", con año solo si no es el actual
function range(first, last, thisYear = new Date().getFullYear()) {
  const a = new Date(first + 'T12:00'), b = new Date(last + 'T12:00');
  const fmt = (d, month, year) => d.toLocaleDateString('es-ES', { day: 'numeric', ...(month && { month: 'long' }), ...(year && { year: 'numeric' }) });
  const sameYear = a.getFullYear() === b.getFullYear();
  const lastYear = b.getFullYear() !== thisYear || !sameYear;
  if (first === last) return `El ${fmt(b, true, lastYear)}`;
  return `Del ${fmt(a, !(sameYear && a.getMonth() === b.getMonth()), !sameYear)} al ${fmt(b, true, lastYear)}`;
}

// "1,9 de 3,1 GB"; la unidad solo una vez si es la misma
function sizePair(done, total) {
  const a = size(done), b = size(total);
  return `${a.slice(-2) === b.slice(-2) ? a.slice(0, -3) : a} de ${b}`;
}

function remaining(seconds) {
  if (seconds < 60) return `quedan unos ${Math.max(5, Math.ceil(seconds / 5) * 5)} s`;
  return `quedan unos ${n(Math.ceil(seconds / 60))} min`;
}

// Firma de cámara de carrete: '26 12 18 en la foto, '26 12 en la carpeta
const stamp = day => `'${day.slice(2, 4)} ${day.slice(5, 7)} ${day.slice(8, 10)}`;
const folderStamp = path => { const m = path.match(/(\d{2})(\d{2})-(\d{2})$/); return m ? `'${m[2]} ${m[3]}` : ''; };

// ---------- Actualizaciones ----------

// ¿La versión a es más nueva que b? Semver: 0.1.0-beta < 0.1.0-beta.2 < 0.1.0 < 0.1.1
function newer(a, b) {
  const parse = v => { const [core, pre = ''] = v.replace(/^v/, '').split(/-(.*)/s); return [...core.split('.').map(Number), pre]; };
  const x = parse(a), y = parse(b);
  for (let i = 0; i < 3; i++) if (x[i] !== y[i]) return x[i] > y[i];
  if (x[3] === y[3]) return false;
  if (!x[3] || !y[3]) return !x[3]; // sin "-beta" es la versión final, más nueva
  return x[3].localeCompare(y[3], 'en', { numeric: true }) > 0;
}

// "0.1.0-beta" → "0.1.0 Beta"
const versionText = v => v.replace(/^v/, '').replace(/-(\w)(.*)$/, (_, c, rest) => ` ${c.toUpperCase()}${rest.replace(/\./g, ' ')}`);

const updateKey = 'revelado.updates';
let cached = null;
let checking = null;
try { cached = JSON.parse(localStorage.getItem(updateKey)); }
catch { /* La caché puede estar dañada o el almacenamiento desactivado. */ }

function saveCheck(entry) {
  cached = entry;
  try { localStorage.setItem(updateKey, JSON.stringify(entry)); }
  catch { /* La caché en memoria sigue disponible. */ }
}

function limitError(until) {
  // Redondear hacia arriba para no sugerir un reintento antes del desbloqueo.
  const time = new Date(Math.ceil(until / 60000) * 60000);
  const hour = time.toLocaleTimeString('es-ES', { hour: '2-digit', minute: '2-digit' });
  return new Error(`Has alcanzado el límite de consultas de GitHub. Vuelve a intentarlo a las ${hour}`);
}

async function findUpdate(s, manual = false) {
  if (checking) return checking;
  if (cached?.retryAt > Date.now()) throw limitError(cached.retryAt);
  const key = `${s.repo}/${s.package}/${s.version}`;
  if (!manual && cached?.key === key && cached.expires > Date.now()) return cached.result;
  checking = fetchUpdate(s);
  try {
    const result = await checking;
    saveCheck({ key, result, expires: Date.now() + 3600000 });
    return result;
  } finally { checking = null; }
}

// La release más nueva publicada (incluidas las beta) si es más nueva que la instalada; si no, null
async function fetchUpdate(s) {
  const r = await fetch(`https://api.github.com/repos/${s.repo}/releases?per_page=20`, { headers: { Accept: 'application/vnd.github+json' } });
  if (r.status === 403 || r.status === 429) {
    const wait = Number(r.headers.get('Retry-After'));
    const exhausted = r.headers.get('X-RateLimit-Remaining') === '0';
    if (exhausted || wait > 0 || r.status === 429) {
      const reset = exhausted ? Number(r.headers.get('X-RateLimit-Reset')) * 1000 : 0;
      const now = Date.now();
      const until = Math.max(reset || 0, now + (wait || 0) * 1000);
      const retryAt = until > now ? until : now + 60000;
      saveCheck({ retryAt });
      throw limitError(retryAt);
    }
  }
  if (!r.ok) throw new Error(`GitHub respondió ${r.status}`);
  const best = (await r.json()).filter(x => !x.draft).reduce((a, x) => (!a || newer(x.tag_name, a.tag_name) ? x : a), null);
  if (!best || !newer(best.tag_name, s.version)) return null;
  const ends = { exe: '-setup.exe', appimage: '.AppImage', deb: '.deb' }[s.package];
  const asset = best.assets.find(a => a.name.endsWith(ends));
  return { version: best.tag_name, url: asset ? asset.browser_download_url : best.html_url };
}

let update = null;     // versión nueva encontrada, para el botón Descargar

// ---------- Vistas ----------
let phone = 'Teléfono';
let found = null;      // último Found, para volver desde las confirmaciones
let selected = [];     // grupos marcados (Ajustes y casillas del estado 1)
let started;

const head = (status = 'USB') => `<div class="head">${icons.phone}<b>${esc(phone)}</b><span class="meta">${status}</span></div>`;
const destination = path => `<div class="dest">${icons.folder}<code class="tail" title="${esc(path)}"><bdi dir="ltr">${esc(path)}</bdi></code><a href="#" data-do="choose">Cambiar</a></div>`;
const btn = (cls, label, action, key = '') => `<button class="${cls}" data-do="${action}"${key ? ` data-key="${key}"` : ''}>${label}</button>`;
const message = (title, text, buttons) => `
  ${head()}
  <div class="figure"><h2>${title}</h2><p>${text}</p></div>
  <div class="actions">${buttons}</div>`;

const views = {
  found(s) {
    s.urls ??= s.thumbs.map(t => URL.createObjectURL(new Blob([new Uint8Array(t)], { type: 'image/jpeg' })));
    const t = totals(s);
    const photos = s.urls.map((u, i) =>
      `<div class="ph"><img src="${u}" alt="">${i === s.urls.length - 1 && t.last ? `<span class="stamp">${stamp(t.last)}</span>` : ''}</div>`).join('');
    const rest = t.count - s.urls.length;
    const strip = s.urls.length ? `<div class="strip">${photos}${rest > 0 ? `<div class="ph more">+${n(rest)}</div>` : ''}</div>` : '';
    const rows = s.groups.map(g => {
      const on = selected.includes(g.id);
      const what = g.count ? `${n(g.count)} · ${size(g.bytes)}` : 'al día';
      const del = g.delete && g.all_count ? `<a href="#" data-do="delete-confirm" data-group="${g.id}">Borrar</a>` : '';
      return `<label class="row"><input type="checkbox" data-pick="${g.id}"${on ? ' checked' : ''}><span>${esc(g.label)}</span><span class="n">${what}</span>${del}</label>`;
    }).join('');
    const media = t.ids.every(id => id === 'camera' || id === 'whatsapp' || id === 'screenshots');
    const figure = t.count
      ? `<div class="big">${n(t.count)}<span>${media ? (t.count === 1 ? 'foto o vídeo nuevo' : 'fotos y vídeos nuevos') : (t.count === 1 ? 'archivo nuevo' : 'archivos nuevos')}</span></div>
         <div class="sub">${range(t.first, t.last)} · ${size(t.bytes)}</div>`
      : `<h2>No hay nada nuevo en lo marcado</h2>`;
    return `
      ${head()}
      ${strip}
      <div class="figure">${figure}</div>
      <div class="folders">${rows}</div>
      ${destination(s.dest)}
      <div class="actions">
        ${btn('quiet', 'Ahora no', 'dismiss', 'esc')}
        ${t.move_count ? btn('secondary', 'Mover', 'confirm') : ''}
        ${t.count ? btn('primary', 'Copiar', 'copy', 'enter') : ''}
      </div>`;
  },
  confirm(s) {
    const t = totals(s);
    const old = t.move_count - t.count;
    const what = t.count ? `Se copian ${t.count === 1 ? 'la nueva' : `las ${n(t.count)} nuevas`} y se borran del móvil` : 'Se borran del móvil';
    const also = old > 0 ? `${t.count ? ', junto a ' : ' '}${n(old)} que ya estaban copiadas` : '';
    return `
      ${head()}
      <div class="figure">
        <div class="big">${size(t.move_bytes)}<span>libres en el móvil</span></div>
        <div class="sub">${what}${also}</div>
      </div>
      <div class="dest">${icons.alert}<span>Solo se borra cada archivo tras comprobar su copia</span></div>
      <div class="actions">
        ${btn('secondary', 'Volver', 'back', 'esc')}
        ${btn('primary', 'Sí, mover', 'move', 'enter')}
      </div>`;
  },
  // Borrar sin copiar (solo capturas). Enter vuelve atrás: borrar exige pulsar el botón
  'delete-confirm'(g) {
    return `
      ${head()}
      <div class="figure">
        <div class="big">${size(g.all_bytes)}<span>libres en el móvil</span></div>
        <div class="sub">Se borran del móvil ${g.all_count === 1 ? 'la captura' : `las ${n(g.all_count)} capturas`} de pantalla. No se copian al PC</div>
      </div>
      <div class="dest">${icons.alert}<span>Esto no se puede deshacer</span></div>
      <div class="actions">
        ${btn('secondary', 'Volver', 'back', 'esc enter')}
        ${btn('primary', 'Sí, borrar', 'delete')}
      </div>`;
  },
  progress(s) {
    const action = { copy: 'Copiando', move: 'Moviendo', delete: 'Borrando' }[s.mode];
    return `
      ${head(action + ' · USB')}
      <div class="figure">
        <div class="big"><b id="count"></b><span>de ${n(s.total)} ${s.total === 1 ? 'archivo' : 'archivos'}</span></div>
        <div class="sub" id="bytes"></div>
      </div>
      <div class="bar" role="progressbar" aria-label="${action}"><i></i></div>
      <div class="now">
        <div class="tail"><bdi dir="ltr" id="file"></bdi></div>
        ${s.mode === 'delete' ? '' : '<div class="folder"><div class="tail"><bdi dir="ltr" id="folder"></bdi></div></div>'}
      </div>
      <div class="actions"><span id="eta"></span>${btn('secondary', 'Cancelar', 'cancel')}</div>`;
  },
  done(s) {
    const total = s.mode === 'copy' ? s.copied : s.deleted;
    const label = { copy: ['copiado', 'copiados'], move: ['movido', 'movidos'], delete: ['borrado', 'borrados'] }[s.mode][total === 1 ? 0 : 1];
    const notes = [
      s.mode !== 'copy' && s.kept ? `${n(s.kept)} se ${s.kept === 1 ? 'quedó' : 'quedaron'} en el móvil` : '',
      s.mode === 'copy' && s.failed ? `${n(s.failed)} no se ${s.failed === 1 ? 'pudo' : 'pudieron'} copiar` : '',
    ].filter(Boolean).map(t => `<p>${t}</p>`).join('');
    // Las más recientes primero; con muchos meses, solo las 5 primeras y el resto en una línea
    const folders = [...s.folders].sort((a, b) => b[0].slice(-7).localeCompare(a[0].slice(-7)));
    const rows = folders.slice(0, 5).map(([path, count]) =>
      `<div class="row"><code>${folderStamp(path)}</code><span>${esc(path)}</span><span class="n">${n(count)}</span></div>`).join('')
      + (folders.length > 5 ? `<div class="row"><span>y ${n(folders.length - 5)} carpetas más</span></div>` : '');
    return `
      ${head()}
      <div class="figure">
        <div class="big">${n(total)}<span>${label}</span></div>
        ${s.mode !== 'copy' && s.free != null ? `<div class="sub">${size(s.free)} libres en el móvil</div>` : ''}
        <div class="ok">${icons.check}Ya puedes desconectar el teléfono</div>
        ${notes}
      </div>
      ${rows ? `<div class="folders">${rows}</div>` : ''}
      <div class="actions">
        ${btn('secondary', 'Cerrar', 'close', 'esc')}
        ${s.mode === 'delete' ? '' : btn('primary', 'Abrir carpeta', 'open', 'enter')}
      </div>`;
  },
  locked: () => message('Desbloquea el teléfono',
    'Si aparece una notificación USB, elige Transferencia de archivos. Esta ventana sigue sola en cuanto el teléfono lo permita',
    btn('secondary', 'Ahora no', 'dismiss', 'esc')),
  error(s) {
    const close = btn('primary', 'Cerrar', 'dismiss', 'esc enter');
    switch (s.kind) {
      case 'busy': return message('Otra aplicación está usando el teléfono',
        'El escritorio lo abrió al conectarlo. Suéltalo para poder copiar las fotos',
        btn('secondary', 'Ahora no', 'dismiss', 'esc') + btn('primary', 'Soltar', 'release', 'enter'));
      case 'space': return message('No cabe en el disco', esc(s.message), btn('secondary', 'Cambiar carpeta', 'rechoose') + close);
      case 'gone': return message('Se ha desconectado el teléfono', esc(s.message), close);
      default: return message('No se pudo leer el teléfono', esc(s.message), close);
    }
  },
  settings: s => `
    <div class="head">${icons.phone}<b>Revelado</b></div>
    <h2>Ajustes</h2>
    ${destination(s.dest)}
    <label class="dest">${icons.power}<span>Iniciar con el sistema</span><input type="checkbox" data-do="autostart"${s.autostart ? ' checked' : ''}></label>
    <div class="figure"><p>Avisar al conectar si hay algo nuevo en</p></div>
    <div class="folders">${s.all.map(([id, label]) =>
      `<label class="row"><input type="checkbox" data-pick="${id}"${s.groups.includes(id) ? ' checked' : ''}><span>${esc(label)}</span></label>`).join('')}</div>
    <label class="dest">${icons.refresh}<span>Buscar actualizaciones al arrancar</span><input type="checkbox" data-do="check-updates"${s.check_updates ? ' checked' : ''}></label>
    <div class="figure"><p id="update" role="status">Versión ${esc(versionText(s.version))}</p></div>
    <div class="actions">
      ${btn('secondary', 'Buscar actualizaciones', 'check')}
      ${btn('primary', 'Cerrar', 'close', 'esc enter')}
    </div>`,
  update: u => `
    <div class="head">${icons.refresh}<b>Revelado</b></div>
    <div class="figure">
      <h2>Hay una versión nueva</h2>
      <p>Revelado ${esc(versionText(u.version))} está disponible. Tienes la ${esc(versionText(u.current))}</p>
    </div>
    <div class="actions">${btn('secondary', 'Ahora no', 'hide', 'esc')}${btn('primary', 'Descargar', 'download', 'enter')}</div>`,
};

// Suma de los grupos marcados que están en el teléfono
function totals(s) {
  const gs = s.groups.filter(g => selected.includes(g.id));
  const sum = k => gs.reduce((a, g) => a + g[k], 0);
  const days = gs.filter(g => g.count);
  return {
    ids: gs.filter(g => g.count).map(g => g.id),
    count: sum('count'), bytes: sum('bytes'), move_count: sum('move_count'), move_bytes: sum('move_bytes'),
    first: days.map(g => g.first).sort()[0] || '', last: days.map(g => g.last).sort().at(-1) || '',
  };
}

// ---------- Pintar ----------
let current = '';

let shownHeight = 0;

function updateProgress(s) {
  const elapsed = (performance.now() - started.at) / 1000;
  const done = s.bytes_done - started.bytes;
  const left = s.bytes_total - s.bytes_done;
  const ratio = s.bytes_total ? s.bytes_done / s.bytes_total : s.done / s.total;
  const bar = pop.querySelector('.bar');
  bar.firstElementChild.style.transform = `scaleX(${ratio})`;
  bar.setAttribute('aria-valuenow', Math.round(ratio * 100));
  pop.querySelector('#count').textContent = n(s.done);
  pop.querySelector('#bytes').textContent = sizePair(s.bytes_done, s.bytes_total);
  // Evitar extrapolar unos pocos KB al resto de una transferencia grande.
  const enough = elapsed > 2 && done >= Math.min(1e6, s.bytes_total / 100);
  pop.querySelector('#eta').textContent = enough && left > 0 ? remaining(elapsed / done * left) : '';
  for (const key of ['file', 'folder']) {
    const node = pop.querySelector('#' + key);
    if (node) node.title = node.textContent = s[key];
  }
}

async function fitPopup(force, activate) {
  const height = Math.ceil(pop.getBoundingClientRect().height);
  if (force || height !== shownHeight) {
    shownHeight = height;
    await invoke('show', { height, activate });
  }
}

async function render(state, data) {
  const changed = state !== current;
  if (!changed && state === 'progress') return updateProgress(data);
  current = state;
  pop.innerHTML = views[state](data);
  if (state === 'progress') {
    started = { at: performance.now(), bytes: data.bytes_done };
    updateProgress(data);
  }
  if (changed) { pop.style.animation = 'none'; pop.offsetHeight; pop.style.animation = ''; }
  await fitPopup(changed || state === 'settings', state === 'settings');
  if (!changed || current !== state) return;
  // Con foco para que Enter funcione, pero sin el anillo hasta que se use el teclado
  (pop.querySelector('[data-key~="enter"]') || pop.querySelector('button'))?.focus({ focusVisible: false });
}

function clearFound() {
  for (const url of found?.urls ?? []) URL.revokeObjectURL(url);
  found = null;
}

function onEvent(ev) {
  if (ev.name) phone = ev.name;
  switch (ev.state) {
    case 'found':
      clearFound();
      // Sin nada nuevo en lo marcado, o tras una copia: se guarda sin enseñar la ventana
      found = ev;
      return ev.notify ? render('found', ev) : undefined;
    case 'gone': clearFound(); current = ''; return invoke('hide');
    default: return render(ev.state, ev);
  }
}

let deleting = null;   // grupo que se va a borrar sin copiar

async function run(action, el) {
  try {
    switch (action) {
      case 'copy': return await invoke('start_copy', { groups: selected });
      case 'move': return await invoke('start_move', { groups: selected });
      case 'delete': return await invoke('start_delete', { groups: [deleting.id] });
      case 'confirm': return render('confirm', found);
      case 'delete-confirm':
        deleting = found.groups.find(g => g.id === el.dataset.group);
        return render('delete-confirm', deleting);
      case 'back': return render('found', found);
      // Tras terminar o desde Ajustes: volver al teléfono si queda algo nuevo en lo marcado
      case 'close':
        if (found && totals(found).count) return render('found', found);
        current = ''; return await invoke('hide');
      case 'cancel': return await invoke('cancel_copy');
      case 'dismiss': clearFound(); current = ''; return await invoke('dismiss');
      case 'open': return await invoke('open_folder');
      case 'hide': current = ''; return await invoke('hide');
      case 'download': current = ''; await invoke('open_release', { url: update.url }); return await invoke('hide');
      case 'check': {
        const line = pop.querySelector('#update');
        const s = await invoke('get_settings');
        line.textContent = 'Buscando…';
        try {
          update = await findUpdate(s, true);
          if (update) line.innerHTML = `Hay una versión nueva: ${esc(versionText(update.version))} · <a href="#" data-do="download">Descargar</a>`;
          else line.textContent = `Versión ${versionText(s.version)}. Es la más reciente`;
        } catch (err) {
          line.textContent = cached?.retryAt > Date.now() ? err.message : `No se pudo comprobar: ${err.message}`;
        }
        if (current === 'settings' && line.isConnected) await fitPopup(false, false);
        return;
      }
      case 'release': return await invoke('release_phone');
      case 'settings': return render('settings', await invoke('get_settings'));
      case 'rechoose': // sin espacio: elegir otra carpeta y volver a ofrecer la copia
        found.dest = (await invoke('choose_folder')).dest;
        return render('found', found);
      case 'choose': {
        const s = await invoke('choose_folder');
        if (found) found.dest = s.dest;
        const code = pop.querySelector('.dest code');
        if (code) code.title = code.firstElementChild.textContent = s.dest;
        return;
      }
    }
  } catch (e) {
    render('error', { kind: 'other', message: String(e) });
  }
}

pop.addEventListener('click', e => {
  const el = e.target.closest('[data-do]');
  if (!el || el.type === 'checkbox') return;
  e.preventDefault();
  run(el.dataset.do, el);
});
pop.addEventListener('change', async e => {
  const id = e.target.dataset.pick;
  if (id) {
    selected = e.target.checked ? [...new Set([...selected, id])] : selected.filter(g => g !== id);
    try { selected = (await invoke('set_settings', { groups: selected })).groups; }
    catch (err) { return render('error', { kind: 'other', message: String(err) }); }
    if (current === 'found') {
      render('found', found);
      pop.querySelector(`[data-pick="${CSS.escape(id)}"]`)?.focus({ preventScroll: true });
    }
    return;
  }
  if (e.target.dataset.do === 'check-updates') {
    try { e.target.checked = (await invoke('set_settings', { checkUpdates: e.target.checked })).check_updates; }
    catch (err) { render('error', { kind: 'other', message: String(err) }); }
    return;
  }
  if (e.target.dataset.do === 'autostart') {
    try { e.target.checked = (await invoke('set_settings', { autostart: e.target.checked })).autostart; }
    catch (err) { render('error', { kind: 'other', message: String(err) }); }
  }
});
// Enter = acción principal (en el estado 1 es Copiar, nunca Mover); Esc = Ahora no / Volver / Cerrar
document.addEventListener('keydown', e => {
  const key = { Enter: 'enter', Escape: 'esc' }[e.key];
  if (!key || (key === 'enter' && e.target.matches('button, a, input'))) return; // ya lo hace el propio control
  const el = pop.querySelector(`[data-key~="${key}"]`);
  if (el) { e.preventDefault(); el.click(); }
});

listen('event', e => onEvent(e.payload));
listen('settings', () => run('settings'));
invoke('get_settings').then(async s => {
  selected = s.groups;
  const ev = await invoke('current');
  if (ev) await onEvent(ev);
  // Al arrancar, en silencio: solo se enseña si hay versión nueva y la ventana no está ocupada con el teléfono
  if (!s.check_updates) return;
  try { update = await findUpdate(s); } catch { return; }
  if (update && !current) render('update', { ...update, current: s.version });
});
