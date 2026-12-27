const { invoke, convertFileSrc } = window.__TAURI__.core;
const win = window.__TAURI__.window.getCurrentWindow();
const $ = (q, el = document) => el.querySelector(q);
const all = (q, el = document) => [...el.querySelectorAll(q)];
const esc = (s) => String(s).replace(/[&<>"']/g, (c) => '&#' + c.charCodeAt(0) + ';');
const gb = (n) => (!n ? '' : n < 1e8 ? Math.ceil(n / 2 ** 20) + ' MB' : (n / 2 ** 30).toFixed(1) + ' GB');
const join = (...parts) => parts.filter(Boolean).join(', ');
const count = (n) => n + (n === 1 ? ' game' : ' games');

const FILTERS = [['All', 'All games'], ['Steam', 'Steam'], ['Epic', 'Epic'], ['Xbox', 'Xbox'], ['GOG', 'GOG'], ['Ubisoft', 'Ubisoft'], ['EA', 'EA'], ['Battle.net', 'Battle.net'], ['Folder', 'Folders'], ['Other', 'Other']];
const box = (x, y, w = 3.5, h = 3.5) => `M${x + 1.5} ${y}h${w}a1.5 1.5 0 0 1 1.5 1.5v${h}a1.5 1.5 0 0 1-1.5 1.5h-${w}a1.5 1.5 0 0 1-1.5-1.5v-${h}a1.5 1.5 0 0 1 1.5-1.5z`;
const NAV = [['home', 'Home', 'M3 9.5 11 3l8 6.5V18a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1zM8.5 15h5'], ['library', 'Library', box(3, 3) + box(12.5, 3) + box(3, 12.5) + box(12.5, 12.5)],
  ['storage', 'Storage', box(3, 4, 13, 3) + box(3, 12, 13, 3) + 'M15.5 7h.01M15.5 15h.01'],
  ['find', 'Find games', 'M3 17V6a1.5 1.5 0 0 1 1.5-1.5h3.8L10.5 7h7A1.5 1.5 0 0 1 19 8.5V17a1.5 1.5 0 0 1-1.5 1.5h-13A1.5 1.5 0 0 1 3 17zM11 10.5v5M8.5 13h5'],
  ['settings', 'Settings', 'M3 6.5h7.5M15.5 6.5H19M3 15.5h3.5M11.5 15.5H19M15.5 6.5a2.5 2.5 0 1 1-5 0a2.5 2.5 0 1 1 5 0zM11.5 15.5a2.5 2.5 0 1 1-5 0a2.5 2.5 0 1 1 5 0z']];
// Library tile sizes by how many games are showing, so the rows close up without gaps
const SPANS = { 1: ['s82'], 2: ['s42', 's42'], 3: ['s42', 's22', 's22'], 4: ['s42', 's22', 's21', 's21'], 5: ['s42', 's22', 's22', 's41', 's41'], 12: ['s42', 's22', 's31'] };
const STOP = '<svg aria-hidden="true" width="16" height="16" viewBox="0 0 16 16" fill="currentColor"><rect x="1.5" y="1.5" width="13" height="13" rx="2.5"/></svg>';
const ICONS = [['joystick', 'Joystick'], ['dpad', 'D-pad'], ['glass', 'Game covers'], ['cabinet', 'Arcade machine'], ['cartridge', 'Cartridge'], ['pad', 'Controller']];
const mark = () => `<img class="mark" src="icons/${s.icon}.webp" alt="">`;
const icon = (d, size = 21) => `<svg aria-hidden="true" width="${size}" height="${size}" viewBox="0 0 22 22" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="${d}"/></svg>`;
const PIN = 'M8 3h6l-.6 5.5L16.5 12v1.5h-11V12l3.1-3.5zM11 13.5V20';
const PLAY = '<svg aria-hidden="true" width="16" height="18" viewBox="0 0 16 18" fill="currentColor"><path d="M3 2.2v13.6L14 9z"/></svg>';

const MATCH = 'Match the game', OWN = 'Your own';
const ACCENTS = [['White', '#FFFFFF'], ['Violet', '#BBA3FF'], ['Blue', '#79B6FF'], ['Teal', '#58D9C8'], ['Green', '#93DF72'], ['Amber', '#FFC659'], ['Coral', '#FF9079'], ['Pink', '#FF97CB']];
// name, panel color, page color
const BASES = [['Midnight', '16,18,26', '8,10,16'], ['Black', '12,12,12', '0,0,0'], ['Ocean', '8,30,44', '3,14,22'], ['Forest', '12,32,25', '5,16,12'], ['Plum', '33,18,42', '16,7,21'], ['Wine', '40,15,23', '19,6,10']];

const kept = JSON.parse(localStorage.kept || '{}');
// everything the app remembers, and how it starts out
const saved = { id: undefined, top: [], layout: 'desktop', side: 'list', pins: null, accent: MATCH, own: '#FF5C8A', base: 'Midnight', hide: [], skip: [], sort: 'size', icon: 'joystick', moving: true, art: true, first: 'home', after: 'close', ...kept };
const s = { ...saved, view: saved.first, filter: 'All', query: '', copy: 0 };
const sizes = JSON.parse(localStorage.sizes || '{}');
// games that are open right now, the one being closed, and the one that would not close
let live = [], closing, stuck;
// which small menu is open: 'more' next to Play, or 'sources' in the sidebar
let menu;
// seconds played and when it was last open, by game
let times = {};
const SORTS = [['size', 'Biggest'], ['name', 'A to Z'], ['last', 'Recent'], ['most', 'Most played']];
const BY = { size: () => 0, name: (a, b) => a.name.localeCompare(b.name), last: (a, b) => (times[b.id]?.[1] || 0) - (times[a.id]?.[1] || 0), most: (a, b) => (times[b.id]?.[0] || 0) - (times[a.id]?.[0] || 0) };
let raw = [], games = [], loaded = false, boot = false;
const keep = () => { for (const k in saved) kept[k] = s[k]; localStorage.kept = JSON.stringify(kept); };

// pictures saved by the first versions have no sharp cover
const poster = (g) => (g.art.version >= 2 ? 'poster.jpg' : 'cover.jpg');
const pic = (g, name) => convertFileSrc(g.dir + '\\' + name) + '?v=' + (g.art?.stamp || 0);
const from = (g) => (g.copies.length > 1 ? g.copies.length + ' copies' : g.copies[0].from);
const find = (id) => games.find((g) => g.id === id);
const inside = (g, f) => f === 'All' || g.copies.some((c) => c.source === f);
// the games you made big in Library, then the largest ones
const tops = () => [...new Set([...s.top, ...games.map((g) => g.id)])].filter(find).slice(0, 3);
// these four only show up when you have a game from them
const RARE = ['GOG', 'Ubisoft', 'EA', 'Battle.net'];
const stores = () => FILTERS.filter(([id]) => !RARE.includes(id) || raw.some((g) => inside(g, id)));
const filters = () => stores().filter(([id]) => !s.hide.includes(id));
// until you pin something yourself, your three top games are pinned
const pins = () => (s.pins || tops()).filter(find);

/* Search forgives spaces, accents, short forms and small typing mistakes. */
const plain = (t) => t.normalize('NFD').replace(/[\u0300-\u036f'’]/g, '').toLowerCase();
const parts = (t) => plain(t).match(/[\p{L}\p{N}]+/gu) || [];
// how many letters differ between what you typed and the start of a word
function slips(typed, word) {
  let row = [...Array(word.length + 1).keys()];
  for (let i = 1; i <= typed.length; i++) {
    let last = row[0]; row[0] = i;
    for (let j = 1; j <= word.length; j++) [last, row[j]] = [row[j], Math.min(row[j] + 1, row[j - 1] + 1, last + (typed[i - 1] !== word[j - 1]))];
  }
  return Math.min(...row);
}
function matches(list, query) {
  const typed = parts(query), whole = typed.join('');
  if (!whole) return list;
  const good = list.filter((g) => { const w = parts(g.name); return w.join('').includes(whole) || (whole.length > 1 && w.map((x) => x[0]).join('').startsWith(whole)) || typed.every((t) => w.some((x) => x.startsWith(t))); });
  return good.length ? good : list.filter((g) => { const w = parts(g.name); return typed.every((t) => w.some((x) => slips(t, x) <= (t.length > 7 ? 2 : t.length > 3 ? 1 : 0))); });
}
// in a narrow window the wide sidebars make room by turning into the slim one
const sideNow = () => (innerWidth < 1000 ? 'slim' : s.side);
const shown = () => {
  const pinned = pins();
  return matches(games.filter((g) => inside(g, s.filter)), s.query).sort((a, b) => pinned.includes(b.id) - pinned.includes(a.id) || BY[s.sort](a, b));
};
const cover = (g) => (g.art?.cover ? `<img src="${pic(g, 'cover.jpg')}" alt="" loading="lazy" decoding="async">` : `<span class="bare">${g.icon ? `<img src="${pic(g, 'icon.png')}" alt="">` : ''}${esc(g.name)}</span>`);
// the space a game takes, counting only the copies the filter shows
const used = (g) => g.copies.filter((c) => s.filter === 'All' || c.source === s.filter).reduce((t, c) => t + c.size, 0);
const title = (g) => (g.art?.logo ? `<img src="${pic(g, 'logo.png')}" alt="${esc(g.name)}" class="${g.art.dark_logo ? 'dark' : ''}">` : '');

const clock = (n) => (n < 60 ? 'under a minute' : n < 3600 ? Math.round(n / 60) + ' min' : n < 36000 ? Math.floor(n / 3600) + ' h ' + Math.floor(n % 3600 / 60) + ' min' : Math.round(n / 3600) + ' h');
const ago = (t) => { const days = Math.round((new Date().setHours(0, 0, 0, 0) - new Date(t * 1000).setHours(0, 0, 0, 0)) / 864e5); return days < 1 ? 'today' : days < 2 ? 'yesterday' : days < 30 ? days + ' days ago' : new Date(t * 1000).toLocaleDateString(undefined, { day: 'numeric', month: 'short', year: 'numeric' }); };
const played = (g) => { const t = times[g.id]; return t ? `Played ${clock(t[0])}, last ${ago(t[1])}` : ''; };

let last;
function setGames(list) {
  // until a folder is measured again, show the size it had last time
  for (const c of list.flatMap((g) => g.copies)) c.size = sizes[c.dir] = c.size || sizes[c.dir] || 0;
  localStorage.sizes = JSON.stringify(sizes);
  if (last === (last = JSON.stringify(list))) return;
  raw = list; loaded = true;
  gather();
  draw();
}

/* Leaves out the sources hidden in Settings and the games unticked in Find games. Rust knows a copy by its place in the full list, so that number is kept. */
function gather() {
  games = raw.map((g) => ({ ...g, copies: g.copies.map((c, n) => ({ ...c, n })).filter((c) => !s.hide.includes(c.source) && !s.skip.includes(c.dir)) })).filter((g) => g.copies.length)
    .map((g) => ({ ...g, size: g.copies.reduce((t, c) => t + c.size, 0) })).sort((a, b) => b.size - a.size);
  // until you pick one yourself, the biggest game is selected
  if (!kept.id || !find(s.id)) s.id = games[0]?.id;
}

const light = (hex) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255).map((v) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4)).reduce((t, v, i) => t + v * [0.2126, 0.7152, 0.0722][i], 0);
// a color picked too dark to see on the dark page is lightened until it reads
const lift = (hex) => {
  while (light(hex) < 0.2) hex = '#' + [1, 3, 5].map((i) => Math.round(parseInt(hex.slice(i, i + 2), 16) * 0.88 + 255 * 0.12).toString(16).padStart(2, '0')).join('');
  return hex;
};
function theme(tint) {
  const ac = s.accent === MATCH ? tint || '#FFFFFF' : s.accent === OWN ? lift(s.own) : ACCENTS.find((a) => a[0] === s.accent)[1];
  const [, g, d] = BASES.find((b) => b[0] === s.base);
  for (const [k, v] of [['--ac', ac], ['--ai', light(ac) > 0.18 ? '#0C0E14' : '#FFFFFF'], ['--g', g], ['--d', d]]) document.documentElement.style.setProperty(k, v);
}

/* Banners are decoded before they are shown, and the two next to it are made ready, so moving never waits for a picture. */
const heroes = new Map();
function hero(g) {
  const url = pic(g, 'hero.jpg');
  if (!heroes.has(url)) {
    const e = new Image();
    e.className = 'hero' + (g.art.bright ? ' bright' : ''); e.alt = ''; e.src = url; e.style.objectPosition = g.art.focus + '% 50%';
    heroes.set(url, e);
  }
  return heroes.get(url);
}

let turn = 0;
async function scene() {
  const g = find(s.id), mine = ++turn, stage = $('#stage');
  theme(g?.art?.tint);
  if (!g?.art?.hero) { all('.hero.on, .back.on').forEach((e) => e.classList.remove('on')); $('body').style.removeProperty('--blur'); return tidy(null, mine); }
  const blur = `url("${pic(g, 'blur.jpg')}")`;
  const [off, on] = [$('.back:not(.on)'), $('.back.on')];
  if (on?.dataset.blur !== blur) {
    off.style.backgroundImage = blur; off.dataset.blur = blur; off.classList.add('on'); on?.classList.remove('on');
    $('body').style.setProperty('--blur', blur);
  }
  if (s.view !== 'home' && !document.body.classList.contains('starting')) return tidy(null, mine);
  const next = hero(g), now = $('.hero.on');
  if (now === next) return tidy(next, mine);
  try { await next.decode(); } catch { heroes.delete(next.getAttribute('src')); return; }
  if (mine !== turn) return;
  if (!next.isConnected) stage.insertBefore(next, $('.scrim'));
  next.style.setProperty('--way', way); now?.style.setProperty('--way', -way);
  next.offsetWidth; // so it fades in instead of appearing
  next.classList.add('on');
  all('.hero.on').forEach((e) => { if (e !== next) e.classList.remove('on'); });
  tidy(next, mine);
}

const tidy = (shown_, mine) => setTimeout(() => {
  if (mine !== turn) return;
  const l = shown_ ? shown() : [], i = l.findIndex((g) => g.id === s.id);
  const near = i < 0 ? [] : [l[i + 1], l[i - 1]].filter((g) => g?.art?.hero).map(hero);
  near.forEach((e) => e.decode().catch(() => {}));
  for (const [url, e] of heroes) if (e !== shown_ && !near.includes(e)) heroes.delete(url);
  all('.hero').forEach((e) => { if (e !== shown_) e.remove(); });
}, 450);

// the round button on a tile: starts the game, or shows it when it is already open
const quick = (g, kind) => (live.includes(g.id) ? `<button class="${kind} live" data-do="enter" data-id="${g.id}" aria-label="${esc(g.name)} is running, show it" title="Running">${STOP}</button>`
  : `<button class="${kind}" data-do="play" data-id="${g.id}" aria-label="Play ${esc(g.name)}" title="Play">${PLAY}</button>`);

const pressed = (yes) => `aria-pressed="${yes}"`;
const cards = (list, kind) => list.map((g) => `<button class="${kind} ${live.includes(g.id) ? 'live' : ''}" data-do="show" data-id="${g.id}" ${pressed(g.id === s.id)} aria-label="${esc(join(g.name, live.includes(g.id) && 'running', from(g), gb(g.size)))}" title="${esc(g.name)}">${cover(g)}</button>`).join('');
const sources = (kind, long) => filters().map(([id, name]) => `<button class="${kind}" data-do="filter" data-id="${id}" ${pressed(s.filter === id)}>${id === 'All' && !long ? 'All' : name} <span>${games.filter((g) => inside(g, id)).length}</span></button>`).join('');

/* The sidebar, in the shape picked in Settings. */
const SIDES = {
  list: () => `<div class="brand" data-tauri-drag-region>${mark()}Allcade</div>
    <div class="pages">${NAV.map(([id, name, d]) => `<button class="tab" data-do="view" data-id="${id}" ${pressed(s.view === id)} aria-label="${name}" title="${name}">${icon(d)}${s.view === id ? `<span>${name.split(' ')[0]}</span>` : ''}</button>`).join('')}</div>
    <div class="which"><button class="drop" data-do="menu" data-id="sources" aria-expanded="${menu === 'sources'}">${FILTERS.find((f) => f[0] === s.filter)[1]}<svg aria-hidden="true" width="12" height="8" viewBox="0 0 12 8" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M1.5 1.5 6 6l4.5-4.5"/></svg></button><span>${shown().length}</span>${menu === 'sources' ? `<div class="pop" role="group" aria-label="Show games from">${sources('opt', true)}<hr>${SORTS.map(([id, name]) => `<button class="opt" data-do="set" data-id="sort:${id}" ${pressed(s.sort === id)}>${name}${s.sort === id ? icon('M5 11.5 9 15.5 17 6.500', 18) : ''}</button>`).join('')}</div>` : ''}</div>
    <div class="list" role="group" aria-label="Your games">${shown().map((g) => { const on = live.includes(g.id); return `<button class="entry ${on ? 'live' : ''}" data-do="show" data-id="${g.id}" ${pressed(g.id === s.id)}><span class="thumb">${cover(g)}</span><span class="who"><b>${esc(g.name)}</b><span>${on ? 'Running' : esc(from(g))}</span></span>${pins().includes(g.id) ? `<span class="pinned" role="img" aria-label="Pinned">${icon(PIN, 17)}</span>` : ''}</button>`; }).join('')}</div>`,
  slim: () => `<div class="brand" data-tauri-drag-region>${mark()}</div>
    ${NAV.map(([id, name, d], i) => (i === 4 ? `<div class="pins" role="group" aria-label="Pinned games">${cards(pins().map(find), 'pin')}</div>` : '') + `<button class="step" data-do="view" data-id="${id}" ${pressed(s.view === id)}>${icon(d)}${name.split(' ')[0]}</button>`).join('')}`,
  open: () => `<div class="brand" data-tauri-drag-region>${mark()}Allcade</div>
    <div class="words">${NAV.map(([id, name]) => `<button class="word" data-do="view" data-id="${id}" ${pressed(s.view === id)}>${name}</button>`).join('')}</div>
    <div class="froms" role="group" aria-label="Show games from">${sources('from')}</div>
    <div class="pins" role="group" aria-label="Pinned games">${cards(pins().slice(0, 3).map(find), 'trio')}</div>`,
  console: () => NAV.map(([id, name, d]) => `<button class="round" data-do="view" data-id="${id}" ${pressed(s.view === id)} aria-label="${name}" title="${name}">${icon(d, 22)}</button>`).join('')
    + `<button class="round" data-do="desktop" aria-label="Back to a normal window" title="Back to a normal window (Esc)">${icon('M8 3v5H3M14 3v5h5M8 19v-5H3M14 19v-5h5', 22)}</button>`
};

function menus() {
  const side = s.layout === 'console' ? 'console' : sideNow(), nav = $('.side'), at = $('.list')?.scrollTop;
  document.body.className = [s.layout, side === 'console' ? '' : 'side-' + side, s.view, s.moving ? '' : 'still', s.art ? '' : 'plain'].join(' ');
  nav.className = side === 'console' ? 'side glass' : 'side';
  nav.innerHTML = SIDES[side]();
  if (at) $('.list')?.scrollTo(0, at);
  $('.tabs').innerHTML = sources('');
  $('.search').classList.toggle('has', !!s.query);
  rove();
}
/* Tab stops once at a list of games, and the arrow keys move inside it. */
function rove() {
  for (const q of ['.entry', '.game']) { const l = all(q), on = l.find((e) => e.ariaPressed === 'true') || l[0]; l.forEach((e) => { e.tabIndex = e === on ? 0 : -1; }); }
}
// the slim sidebar has no room for the sources, so they sit above the games
const above = () => (s.layout === 'desktop' && sideNow() === 'slim' ? `<div class="froms" role="group" aria-label="Show games from">${sources('from')}</div>` : '');

function info() {
  const g = find(s.id), el = $('.info');
  if (!g || !el) return;
  const run = live.includes(g.id), held = el.contains(document.activeElement) && document.activeElement.dataset.do;
  el.innerHTML = `<h1>${title(g) || esc(g.name)}</h1>
    ${g.art?.about ? `<p class="about">${esc(g.art.about)}</p>` : ''}
    ${played(g) ? `<p class="played">${played(g)}</p>` : ''}
    <div class="set">${run ? `<button class="play" data-do="stop" ${closing === g.id ? 'disabled' : ''}><span>${STOP}</span>${closing === g.id ? 'Closing' : stuck === g.id ? 'Force stop' : 'Stop'}</button>` : `<button class="play" data-do="play"><span>${PLAY}</span>Play</button>`}
      <button class="dots3 glass" data-do="menu" data-id="more" aria-label="More for ${esc(g.name)}" aria-haspopup="menu" aria-expanded="${menu === 'more'}" title="More"><svg aria-hidden="true" width="22" height="6" viewBox="0 0 22 6" fill="currentColor"><circle cx="3" cy="3" r="2.2"/><circle cx="11" cy="3" r="2.2"/><circle cx="19" cy="3" r="2.2"/></svg></button>${menu === 'more' ? more(g) : ''}</div>
    ${run && stuck === g.id && closing !== g.id ? '<p class="warn">It did not close by itself. Force stop loses anything you have not saved.</p>' : ''}`;
  // drawing replaces the button, so the keyboard stays where it was
  if (held) $(`.set > [data-do=${held}]`, el)?.focus({ preventScroll: true });
  // the menu grows upward from the button, but never past the top of the window
  const pop = $('.pop', el), top = pop?.getBoundingClientRect().top;
  if (top < 64) pop.style.bottom = top - 64 + 'px';
}

const REMOVE = { Steam: 'Uninstall in Steam', Epic: 'Uninstall in Epic', Xbox: 'Uninstall in Windows Settings', GOG: 'Uninstall in Windows Settings', EA: 'Uninstall in Windows Settings', 'Battle.net': 'Uninstall in Windows Settings', Ubisoft: 'Uninstall in Ubisoft Connect', Other: 'Uninstall in Windows Settings' };
function more(g) {
  const c = g.copies[s.copy], other = g.copies[(s.copy + 1) % g.copies.length];
  const place = (x) => (x.source === 'Folder' ? x.dir.split('\\').slice(0, -1).join('\\') : x.from);
  const item = (act, d, text, note = '', id = '') => `<button class="opt" role="menuitem" data-do="${act}" data-id="${esc(id)}">${icon(d, 20)}<span>${esc(text)}${note ? `<small>${esc(note)}</small>` : ''}</span></button>`;
  return `<div class="pop" role="menu" aria-label="More for ${esc(g.name)}">
    <div class="about-it"><span class="thumb">${cover(g)}</span><div><b>${esc(g.name)}</b><span>${gb(c.size)}</span><span title="${esc(c.dir)}">${esc(c.source === 'Folder' ? c.dir : 'From ' + c.from)}</span></div></div>
    ${item('art', 'M4 4h14a1 1 0 0 1 1 1v12a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1zM3.5 15l4.5-4.5 4 4 2.500-2.500 4 4M14 8h.01', 'Change cover and banner')}
    ${item('folder', 'M3 17V6a1.5 1.5 0 0 1 1.5-1.5h3.8L10.5 7h7A1.5 1.5 0 0 1 19 8.5V17a1.5 1.5 0 0 1-1.5 1.5h-13A1.5 1.5 0 0 1 3 17z', 'Open folder')}
    ${g.copies.length > 1 ? item('copy', 'M4 8h13M13 4l4 4-4 4M18 15H5M9 11l-4 4 4 4', `Play the ${place(other)} copy instead`, '', (s.copy + 1) % g.copies.length) : ''}
    ${c.files > 1 ? item('file', 'M6 3h7l4 4v12H6zM12.5 3v4.5H17M9.5 11v5l4-2.5z', 'Start with another file', 'Now ' + c.file) : ''}
    ${item('pin', PIN, pins().includes(g.id) ? 'Unpin from sidebar' : 'Pin to sidebar')}
    ${item('shortcut', 'M9 5H4v13h13v-5M12 4h6v6M18 4l-8 8', 'Create desktop shortcut')}
    <hr>${item('veil', 'M3 3l16 16M9 5.3A9 9 0 0 1 11 5c5 0 8 6 8 6a14 14 0 0 1-2.200 2.900M6 6.800A13 13 0 0 0 3 11s3 6 8 6a8 8 0 0 0 3.500-.8M9.300 9.300a2.500 2.500 0 0 0 3.500 3.500', 'Hide from Allcade')}
    ${REMOVE[c.source] ? item('uninstall', 'M4 6h14M8.5 6V3.5h5V6M6 6l1 13h8l1-13M9.5 10v5M12.5 10v5', REMOVE[c.source]) : item('remove', 'M4 6h14M8.5 6V3.5h5V6M6 6l1 13h8l1-13M9.5 10v5M12.5 10v5', 'Delete from this PC')}</div>`;
}

const empty = () => `<p class="none">${!loaded ? 'Looking for your games' : games.length ? 'No game matches that search.' : raw.length ? 'All your games are hidden. Turn a source back on in Settings.' : 'No games found yet. Put a game in C:\\Games, install one from Steam, Epic, Xbox or another store, or add a folder in Find games.'}</p>`;

function page() {
  const list = shown(), main = $('main');
  if (s.view === 'home') {
    main.innerHTML = `<section class="info" aria-label="Selected game"></section>${s.layout === 'desktop' && sideNow() === 'list' ? (list.length ? '' : empty()) : `<div>${above()}<div class="row" role="group" aria-label="Your games">${cards(list, 'game') || empty()}</div></div>`}`;
    info();
    $('.game[aria-pressed=true]')?.scrollIntoView({ inline: 'center', block: 'nearest' });
    return;
  }
  if (s.view === 'settings') { main.innerHTML = settings(); return; }
  if (s.view === 'storage') { storage(list); return; }
  if (s.view === 'find') { finder(); reveal(); return; }
  const top = tops(), rank = (g) => (s.sort === 'size' && top.includes(g.id) ? top.indexOf(g.id) : 9);
  const spans = SPANS[list.length] || ['s42', 's22'];
  const size = list.reduce((t, g) => t + used(g), 0);
  main.innerHTML = `<div class="head"><h1>${count(list.length)}</h1><p>${size ? gb(size) + ' in total' : ''}</p><div class="seg" role="group" aria-label="Sort by">${SORTS.map(([id, name]) => `<button data-do="set" data-id="sort:${id}" ${pressed(s.sort === id)}>${name}</button>`).join('')}</div></div>${above()}${list.length ? '' : empty()}
    <div class="fit"><div class="bento ${list.length < 5 ? 'tall' : ''}">${[...list].sort((a, b) => rank(a) - rank(b) || BY[s.sort](a, b)).map((g, i) => {
      const span = spans[i];
      const tall = !span || span === 's22', full = tall && g.art?.cover;
      const scene = full ? `<img class="scene tall" src="${pic(g, span ? poster(g) : 'cover.jpg')}" alt="" decoding="async">` : span && g.art?.hero ? `<img class="scene" src="${pic(g, 'scene.jpg')}" alt="" decoding="async">` : '';
      return `<div class="cell ${span ? 'big ' + span : 'small'}" data-id="${g.id}"><div class="slab"><div class="face">${scene || cover(g)}<div class="shade"></div></div>
        <button class="into" data-do="enter" data-id="${g.id}" aria-label="${esc(join(g.name, from(g), gb(g.size)))}"></button>
        <div class="label">${full || !scene ? '' : title(g) || `<b>${esc(g.name)}</b>`}<p>${esc(join(from(g), gb(g.size)))}</p></div>
        ${quick(g, 'act go')}
        ${i && s.sort === 'size' ? `<button class="act grow" data-do="grow" data-id="${g.id}" aria-label="Make ${esc(g.name)} the biggest" title="Make it the biggest"><svg aria-hidden="true" width="18" height="18" viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M11 2.5h4.5V7M15.5 2.5 10.5 7.5M7 15.5H2.5V11M2.5 15.5l5-5"/></svg></button>` : ''}</div></div>`;
    }).join('')}</div></div>`;
  all('.cell').forEach(alive);
}

/* Splits the space in two again and again, so every game gets an area that fits its size. */
function tiles(list, x, y, w, h) {
  if (list.length < 2) return list.map((t) => ({ ...t, x, y, w, h }));
  const total = list.reduce((t, g) => t + g.weight, 0);
  let n = 1, part = list[0].weight;
  while (n < list.length - 1 && part + list[n].weight / 2 < total / 2) part += list[n++].weight;
  const cut = part / total;
  return w > h ? [...tiles(list.slice(0, n), x, y, w * cut, h), ...tiles(list.slice(n), x + w * cut, y, w * (1 - cut), h)]
    : [...tiles(list.slice(0, n), x, y, w, h * cut), ...tiles(list.slice(n), x, y + h * cut, w, h * (1 - cut))];
}

function storage(list) {
  const total = list.reduce((t, g) => t + used(g), 0), main = $('main');
  const free = places.free.map(([d, n]) => `${gb(n)} free on ${d}`).join(', ');
  const doubles = list.filter((g) => g.copies.length > 1), twice = doubles.slice(0, 3).map((g) => `<p>${esc(g.name)} is installed ${g.copies.length === 2 ? 'twice' : g.copies.length + ' times'}. Removing one copy frees ${gb(Math.min(...g.copies.map((c) => c.size)))}.</p>`).join('') + (doubles.length > 3 ? `<p>${doubles.length - 3} more games are installed more than once.</p>` : '');
  main.innerHTML = `<div class="head"><h1>${total ? gb(total) + ' used by ' : ''}${count(list.length)}</h1><p>${free}</p></div>${above()}${list.length ? '' : empty()}<div class="mosaic"></div>${twice}`;
  const area = $('.mosaic'), { width, height } = area.getBoundingClientRect();
  // the smallest games are drawn a little bigger than they are, so they can be read and clicked
  const most = Math.max(6, Math.min(30, Math.floor(width * height / 20000))), big = [...list].sort((a, b) => used(b) - used(a)), few = big.length > most ? big.slice(0, most - 1) : big, rest = big.slice(few.length);
  const least = total * Math.max(0.018, 0.5 / most), sized = few.map((g) => ({ g, weight: Math.max(used(g), least, 1) }));
  // a big library keeps its largest games as tiles and puts the others in one
  if (rest.length) sized.push({ rest, weight: Math.max(Math.min(rest.reduce((t, g) => t + used(g), 0) / 4, sized[0].weight * 2), least, 1) });
  sized.sort((a, b) => b.weight - a.weight);
  area.innerHTML = tiles(sized, 0, 0, width, height).map(({ g, rest, x, y, w, h }) => {
    const at = `left:${x / width * 100}%;top:${y / height * 100}%;width:${w / width * 100}%;height:${h / height * 100}%`;
    if (rest) return `<button class="tile others" data-do="others" data-id="" style="${at}"><span class="in"><span class="name">${rest.length} smaller games<b>${gb(rest.reduce((t, g) => t + used(g), 0))}</b></span></span></button>`;
    const share = used(g) / total, k = share > 0.2 ? 'xl' : share > 0.07 ? 'l' : share > 0.025 ? 'm' : '';
    const tip = esc(join(g.name, from(g), gb(used(g))));
    return `<button class="tile ${k}" data-do="enter" data-id="${g.id}" aria-label="${tip}" title="${tip}" style="${at}"><span class="in">${w < h && g.art?.cover ? `<img class="tall" src="${pic(g, poster(g))}" alt="" decoding="async">` : g.art?.hero ? `<img src="${pic(g, 'scene.jpg')}" alt="" decoding="async">` : ''}<span class="name">${esc(g.name)}<b>${gb(used(g))}</b></span></span></button>`;
  }).join('');
}

let places = { folders: [], tools: [], free: [] };
async function look() {
  const next = await invoke('places');
  if (JSON.stringify(next) === JSON.stringify(places)) return;
  places = next;
  if (s.view === 'storage' || s.view === 'find') draw();
}

/* Find games: every game without a launcher starts as its .exe icon and opens into its art. */
// at most six side by side, and rows of about the same length
const perRow = (n) => Math.ceil(n / Math.ceil(n / 6)) || 1;
const loose = () => raw.flatMap((g) => g.copies.map((c, n) => ({ g, c, n }))).filter((x) => x.c.source === 'Folder').sort((a, b) => b.c.size - a.c.size);
const hunt = { found: 0, lit: 0, done: false, wide: 0, timers: [] };

function finder() {
  const list = loose(), walls = [], ROW = perRow(list.length);
  for (let i = 0; i < Math.max(list.length, 1); i += ROW) walls.push(list.slice(i, i + ROW));
  const panel = ({ g, c, n }, i) => {
    const icon = g.icon ? pic(g, 'icon.png') : '', others = g.copies.filter((x) => x.source !== 'Folder').map((x) => x.from).join(' and ');
    return `<div class="panel" data-n="${i}">${icon ? `<img class="glow" src="${icon}" alt="">` : ''}
      <div class="art" aria-hidden="true">${g.art?.hero ? `<img src="${pic(g, 'scene.jpg')}" alt="">` : ''}</div>
      <button class="into" data-do="look" data-id="${i}" aria-label="Show ${esc(g.name)}"></button>
      ${icon ? `<img class="exe" src="${icon}" alt="">` : ''}
      <label class="pick"><input type="checkbox" data-do="skip" data-id="${esc(c.dir)}" aria-label="Show ${esc(g.name)} in your library"></label>
      <div class="foot"><div class="name">${title(g) || esc(g.name)}</div><b>${gb(c.size)}</b>
        <div class="more"><p>${esc(c.dir)}${others ? `. You also have it on ${esc(others)}.` : ''}</p>
          <div class="starts"><span>Starts with ${esc(c.file)}</span>${c.files > 1 ? `<button class="again" data-do="next" data-id="${i}" aria-label="Use another start file for ${esc(g.name)}">Use another file</button>` : ''}</div></div></div></div>`;
  };
  const chip = (dir) => `<span class="place"><span>${esc(dir)}</span><button data-do="drop" data-id="${esc(dir)}" aria-label="Forget ${esc(dir)}" title="Stops looking here. Your files stay.">Forget</button></span>`;
  $('main').innerHTML = `<div class="head"><div><h1 aria-live="polite" id="found"></h1><p id="note"></p></div>
      <div class="set tools"><button class="more-btn glass" data-do="scan">Scan again</button><button class="save" data-do="see"></button></div></div>
    ${walls.map((w, r) => `<div class="wall">${w.map((x, i) => panel(x, r * ROW + i)).join('')}<div class="slot" aria-hidden="true"><div class="sweep"></div></div></div>`).join('')}
    <div class="under"><button class="add" data-do="add"><svg aria-hidden="true" width="28" height="28" viewBox="0 0 34 34" fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round"><path d="M17 5v24M5 17h24"/></svg><span><b>Add another folder</b>Where you keep games without a launcher</span></button>
      <button class="add" data-do="pc"><svg aria-hidden="true" width="28" height="28" viewBox="0 0 34 34" fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round"><circle cx="15" cy="15" r="10"/><path d="M22.500 22.500 30 30"/></svg><span><b>Scan the whole PC</b>Finds games on every disk, then you pick</span></button>
      <div class="card"><b>Looking in</b><div class="places">${places.folders.map(chip).join('') || 'No folder yet'}</div>${places.tools.length ? `<p>Left out: ${esc(places.tools.join(', '))}, because ${places.tools.length > 1 ? 'they are tools, not games' : 'it is a tool, not a game'}.</p>` : ''}</div></div>`;
}

/* Puts the page at the current moment of the scan, without drawing it again. */
function reveal() {
  const list = loose(), ROW = perRow(list.length), kept = list.filter((x) => !s.skip.includes(x.c.dir)).length, last = list[hunt.found - 1];
  if (hunt.done) hunt.found = hunt.lit = list.length;
  all('.panel').forEach((p, i) => {
    const on = !s.skip.includes(list[i].c.dir);
    for (const [name, yes] of [['in', i < hunt.found], ['lit', i < hunt.lit], ['open', i === hunt.wide && i < hunt.found], ['off', !on]]) p.classList.toggle(name, yes);
    $('input', p).checked = on;
  });
  all('.wall').forEach((w, r) => { w.hidden = !hunt.done && hunt.found < r * ROW; $('.slot', w).classList.toggle('end', list.length > 0 && (hunt.done || hunt.found >= (r + 1) * ROW)); });
  $('.tools').classList.toggle('on', hunt.done);
  $('#found').textContent = !hunt.done ? 'Looking for games' : list.length ? count(list.length) + ' found in your folders' : 'No loose games found';
  $('#note').textContent = !hunt.done ? (last ? `Found ${last.g.name}, starts with ${last.c.file}` : 'Checking every folder for a game') : list.length ? 'These have no launcher. Untick one to leave it out of your library.' : 'Add the folder you keep them in, and they show up here.';
  $('.save').textContent = kept ? `See ${count(kept)} in Library` : 'No games picked';
  $('.save').disabled = !kept;
}

function choose(i) {
  const g = loose()[i]?.g;
  if (g && find(g.id)) { s.id = g.id; s.copy = 0; scene(); }
}
const settle = () => { hunt.timers.forEach(clearTimeout); hunt.timers = []; const n = loose().length; Object.assign(hunt, { found: n, lit: n, done: true, wide: Math.min(hunt.wide, Math.max(n - 1, 0)) }); };
// leaving in the middle of a scan finishes it
const leave = () => { if (s.view === 'find') settle(); };

function start() {
  hunt.wide = 0; settle();
  const n = loose().length;
  if (n && s.moving && !matchMedia('(prefers-reduced-motion: reduce)').matches) {
    Object.assign(hunt, { found: 0, lit: 0, done: false });
    // a long list goes faster, so the whole scan stays under ten seconds
    const step = Math.min(1350, 7000 / n), at = (ms, change) => hunt.timers.push(setTimeout(() => { change(); reveal(); }, ms));
    for (let i = 0; i < n; i++) {
      at(900 + i * step, () => { hunt.found = i + 1; hunt.wide = i; });
      at(900 + (i + 0.48) * step, () => { hunt.lit = i + 1; choose(i); });
    }
    at(1100 + n * step, () => { hunt.wide = 0; settle(); choose(0); });
  }
  draw();
}

function settings() {
  const g = find(s.id), on = (yes) => `aria-pressed="${yes}"`;
  const scene = g?.art?.hero ? `<img src="${pic(g, 'scene.jpg')}" alt="">` : '';
  const covers = games.filter((x) => x.art?.cover).slice(0, 5).map(cover).join('');
  const layout = (id, name, about) => `<button class="way" data-do="${id}" ${on(s.layout === id)}><span class="mini ${id}" aria-hidden="true">${scene}<i class="menu">${'<i></i>'.repeat(id === 'console' ? 5 : 8)}</i><i class="top"></i><i class="find"></i><i class="push"></i><span class="covers">${covers}</span></span><span class="radio"><i></i><span><b>${name}</b>${about}</span></span></button>`;
  const side = (id, name, about) => `<button class="way" data-do="set" data-id="side:${id}" ${on(s.side === id)}><span class="mini m-${id}" aria-hidden="true">${scene}<i class="menu">${id === 'list' ? games.slice(0, 5).map((x) => `<i>${cover(x)}</i>`).join('') : '<i></i>'.repeat(5)}</i><i class="push"></i>${id === 'list' ? '' : `<span class="covers">${covers}</span>`}</span><span class="radio"><i></i><span><b>${name}</b>${about}</span></span></button>`;
  const hidden = raw.filter((x) => !find(x.id) && x.copies.some((c) => s.skip.includes(c.dir)));
  const dots = (key, list) => `<div class="dots" role="group" aria-label="${key === 'accent' ? 'Accent color' : 'Background color'}">${list.map(([name, fill]) => `<button class="dot" data-do="set" data-id="${key}:${name}" ${on(s[key] === name)} aria-label="${name}" title="${name}" style="background:${fill}"></button>`).join('')}`;
  const line = (name, about, control) => `<div class="line"><div><b>${name}</b>${about ? `<p>${about}</p>` : ''}</div>${control}</div>`;
  const sw = (act, id, name, yes) => `<button class="sw" role="switch" data-do="${act}" data-id="${id}" aria-label="${name}" aria-checked="${yes}"></button>`;
  const seg = (key, name, list) => `<div class="seg" role="group" aria-label="${name}">${list.map(([id, text]) => `<button data-do="set" data-id="${key}:${id}" ${on(s[key] === id)}>${text}</button>`).join('')}</div>`;
  return `<div class="head"><h1>Settings</h1></div>
    <div class="ways" role="group" aria-label="Layout">${layout('console', 'Console', 'Full screen, with large floating buttons.')}${layout('desktop', 'Desktop', 'A normal window, with a sidebar and search on top.')}</div>
    ${s.layout === 'desktop' ? `<h2 class="sub">Sidebar</h2><div class="ways" role="group" aria-label="Sidebar">${side('list', 'Your games', 'Every game in a list beside the art.')}${side('slim', 'Slim', 'A narrow strip with icons and pinned games.')}${side('open', 'Open', 'No panel, just page names over the art.')}</div>` : ''}
    <section class="card theme" aria-label="Theme">
      <div><h2>Accent color <span>${s.accent}</span></h2>${dots('accent', [[MATCH, 'conic-gradient(from 200deg,#EDBE66,#FF7F92,#9DB2FF,#77D8CC,#86DC55,#EDBE66)'], ...ACCENTS])}<label class="dot own ${s.accent === OWN ? 'on' : ''}" title="Your own color"><svg aria-hidden="true" width="18" height="18" viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"><path d="M9 3v12M3 9h12"/></svg><input type="color" aria-label="Your own color" value="${s.own}"></label></div></div>
      <div><h2>Background <span>${s.base}</span></h2>${dots('base', BASES.map(([name, panel]) => [name, `rgb(${panel})`]))}</div></div>
    </section>
    <section class="card"><h2>App icon</h2><div class="icons" role="group" aria-label="App icon">${ICONS.map(([id, name]) => `<button data-do="icon" data-id="${id}" ${on(s.icon === id)}><img src="icons/${id}.webp" alt="">${name}</button>`).join('')}</div></section>
    <div class="cards">
      <section class="card"><h2>Look</h2>
        ${line('Animations', 'Pages, covers and menus move', sw('flip', 'moving', 'Animations', s.moving))}
        ${line('Game art behind pages', 'Turn off for a plain dark page', sw('flip', 'art', 'Game art behind pages', s.art))}
        ${line('Open the app on', '', seg('first', 'Open the app on', [['home', 'Home'], ['library', 'Library']]))}</section>
      <section class="card"><h2>Show games from</h2>
        ${stores().slice(1).map(([id, name]) => line(`${name} <span>${raw.filter((x) => inside(x, id)).length}</span>`, '', sw('hide', id, name, !s.hide.includes(id)))).join('')}
        ${hidden.length ? `<h2 class="hid">Hidden games</h2>${hidden.map((x) => line(esc(x.name), '', `<button class="again" data-do="unveil" data-id="${x.id}" aria-label="Show ${esc(x.name)} again">Show</button>`)).join('')}` : ''}</section>
      <section class="card"><h2>On this PC</h2>
        ${line('Look for new games', 'Add your own folders in Find games', '<button class="again" data-do="again">Look again</button>')}
        ${line('Open with Windows', '', sw('boot', '', 'Open with Windows', boot))}
        ${line('While you play', 'Closing the window frees memory', seg('after', 'While you play', [['close', 'Close'], ['stay', 'Stay open']]))}</section>
    </div>`;
}

/* A tile leans toward the mouse. */
function alive(cell) {
  const wake = () => pick(cell.dataset.id);
  const settle = () => { ['--rx', '--ry', '--px', '--py'].forEach((k) => cell.style.removeProperty(k)); };
  cell.addEventListener('pointerenter', wake);
  cell.addEventListener('focusin', wake);
  cell.addEventListener('focusout', settle);
  cell.addEventListener('pointerleave', settle);
  cell.addEventListener('pointermove', (e) => {
    const r = cell.getBoundingClientRect(), x = (e.clientX - r.left) / r.width - 0.5, y = (e.clientY - r.top) / r.height - 0.5, turn = r.width > 250 ? 7 : 20;
    for (const [k, v] of [['--ry', x * turn + 'deg'], ['--rx', -y * turn + 'deg'], ['--px', -x * 3 + '%'], ['--py', -y * 3 + '%']]) cell.style.setProperty(k, v);
  });
}

/* Motion. The new page is always there and clickable at once; animations only play on top of it, and moving fast skips them. */
const quiet = () => !s.moving || matchMedia('(prefers-reduced-motion: reduce)').matches;
const play_ = (e, frames, ms, more) => e?.animate(frames, { duration: ms, easing: 'cubic-bezier(.2,.8,.2,1)', ...more });
// a little past the goal and back, like something with weight
const SPRING = 'linear(0, .28 8%, .72 20%, 1.02 32%, 1.08 42%, 1.05 54%, .99 72%, 1)';
/* A game's page arrives: the logo snaps into focus and Play glows in the game's color. */
function arrive() {
  play_($('.info h1'), [{ opacity: 0, filter: 'blur(14px)', scale: 1.14 }, { opacity: 1, filter: 'blur(0)', scale: 1 }], 380);
  rise(all('.info > :not(h1, .set)'), 40);
  play_($('.play'), [{ outline: '0 solid var(--ac)', outlineOffset: '0px' }, { outline: '3px solid transparent', outlineOffset: '16px' }], 520);
}
const rise = (list, step = 28) => list.forEach((e, i) => play_(e, [{ opacity: 0, translate: '0 14px' }, {}], 240, { delay: Math.min(i * step, 140), fill: 'backwards' }));
const ITEMS = '.entry, .cell, .tile, .game, .pin, .trio, .tab';
const PICKED = ':is(.tab, .entry, .step, .round, .tabs button, .seg button)[aria-pressed=true]';
const itemKey = (e) => e.classList[0] + e.dataset.id;
const groupKey = (e) => 'on ' + e.classList[0] + (e.closest('[aria-label]:not(button)')?.getAttribute('aria-label') || '');
const seen = (r) => r.width && r.bottom > 0 && r.top < innerHeight && r.right > 0 && r.left < innerWidth;

/* Where everything is before a change. */
function snap() {
  const was = new Map();
  for (const e of all(ITEMS)) {
    const b = e.getBoundingClientRect();
    if (seen(b)) was.set(itemKey(e), { x: b.x + b.width / 2, y: b.y + b.height / 2, w: e.offsetWidth, h: e.offsetHeight });
  }
  for (const e of all(PICKED)) was.set(groupKey(e), e.getBoundingClientRect());
  for (const e of all('.sw')) was.set('sw ' + e.ariaLabel, e.ariaChecked);
  return was;
}
/* The highlight travels from the old choice to the new one. */
function slide(e, from) {
  if (!e || !from) return;
  const to = e.getBoundingClientRect();
  if (!seen(to) || Math.abs(from.x - to.x) + Math.abs(from.y - to.y) < 2) return;
  play_(e, [{ transform: `translate(${from.x - to.x}px, ${from.y - to.y}px) scale(${from.width / to.width}, ${from.height / to.height})` }, { transform: 'none' }], 380, { pseudoElement: '::before', easing: SPRING });
}
/* Games that moved glide to their new place, new ones appear. */
function glide(was, fresh) {
  let n = 0;
  for (const e of all(ITEMS)) {
    const from = was.get(itemKey(e)), b = e.getBoundingClientRect(), side = e.closest('.side');
    if (!seen(b)) continue;
    if (from && !(fresh && !side)) {
      const x = from.x - b.x - b.width / 2, y = from.y - b.y - b.height / 2, w = from.w / e.offsetWidth, h = from.h / e.offsetHeight, size = !side && Math.abs(w - 1) + Math.abs(h - 1) > 0.02;
      if (size || Math.abs(x) + Math.abs(y) > 1) play_(e, [{ translate: `${x}px ${y}px`, scale: size ? `${w} ${h}` : 1 }, { translate: '0 0', scale: 1 }], 280);
    } else if (!side || !fresh) {
      const kind = e.classList[0], delay = Math.min(n++ * 22, 200);
      // covers flip up like dealt cards, storage tiles burst out, the rest slides in
      if (kind === 'cell') play_(e, [{ opacity: 0, transform: 'perspective(900px) translateY(70px) rotateX(-50deg) scale(.86)' }, { opacity: 1, offset: 0.45 }, { transform: 'perspective(900px)' }], 440, { delay, fill: 'backwards' });
      else if (kind === 'tile') play_(e, [{ opacity: 0, scale: 0.5 }, { opacity: 1, offset: 0.4 }, { scale: 1 }], 420, { delay, fill: 'backwards', easing: SPRING });
      else play_(e, [{ opacity: 0, translate: side ? '-24px 0' : '60px 0' }, {}], 340, { delay, fill: 'backwards' });
    }
  }
  for (const e of all(PICKED)) slide(e, was.get(groupKey(e)));
  for (const e of all('.sw')) {
    const on = was.get('sw ' + e.ariaLabel);
    if (on && on !== e.ariaChecked) play_(e, [{ transform: `translateX(${on === 'true' ? 22 : 0}px)` }, { transform: `translateX(${on === 'true' ? 0 : 22}px)` }], 200, { pseudoElement: '::after' });
  }
}
/* Something that closes fades out as a picture of itself, so what is under it can be used right away. */
function ghost(e, frames, ms = 130) {
  if (!e || quiet()) return;
  const b = e.getBoundingClientRect(), g = e.cloneNode(true);
  g.removeAttribute('id'); g.inert = true; g.ariaHidden = 'true'; g.classList.add('ghost');
  Object.assign(g.style, { left: b.x + 'px', top: b.y + 'px', width: b.width + 'px', height: b.height + 'px' });
  document.body.append(g);
  play_(g, frames, ms, { fill: 'forwards' }).finished.finally(() => g.remove());
}

let drawnAt = 0, drawnView;
function draw() {
  const rushed = performance.now() - drawnAt < 180, still = rushed || quiet(), before = still ? null : snap(), fresh = drawnView !== s.layout + s.view;
  drawnAt = performance.now(); drawnView = s.layout + s.view;
  // drawing replaces the button you just used, so the keyboard goes back to the new one
  const was = document.activeElement, area = was?.closest('main, nav, header');
  menus(); page(); rove(); scene();
  if (fresh) $('main').scrollTop = 0;
  if (area && was.dataset.do && !was.isConnected) all(`[data-do="${was.dataset.do}"]`, area).find((b) => b.dataset.id === was.dataset.id)?.focus({ preventScroll: true });
  if (still) return;
  glide(before, fresh);
  if (!fresh) return;
  play_($('.side [data-do=view][aria-pressed=true] svg'), [{ scale: 0.6, rotate: '-14deg' }, { scale: 1, rotate: '0deg' }], 420, { easing: SPRING });
  play_($('.word[aria-pressed=true]'), [{ translate: '-16px 0' }, { translate: '0 0' }], 420, { easing: SPRING });
  if (s.view === 'home') { arrive(); rise(all('main .froms')); } else rise(all('main > *').filter((e) => !e.matches('.fit, .mosaic, .wall')));
}

let moved = 0, soon, way = 0;
function pick(id) {
  if (id === s.id) return;
  const was = quiet() ? null : $('.entry[aria-pressed=true]')?.getBoundingClientRect();
  const l = shown();
  way = Math.sign(l.findIndex((g) => g.id === id) - l.findIndex((g) => g.id === s.id));
  s.id = id; s.copy = 0; keep();
  all('[data-do=show]').forEach((b) => b.setAttribute('aria-pressed', b.dataset.id === id));
  rove();
  $('.game[aria-pressed=true]')?.scrollIntoView({ inline: 'center', block: 'nearest', behavior: 'smooth' });
  if (s.view === 'home') $('.entry[aria-pressed=true]')?.scrollIntoView({ block: 'nearest' });
  slide($('.entry[aria-pressed=true]'), was);
  // racing through the row only moves the covers; the page follows when you slow down
  const fast = performance.now() - moved < 160;
  moved = performance.now();
  clearTimeout(soon);
  // Play and the menu button stay still, so they can be clicked right away
  soon = setTimeout(() => { info(); scene(); if (!quiet()) arrive(); }, fast ? 120 : 0);
}

let said;
function say(text, bad) {
  clearTimeout(said);
  const box = $('#status'), had = box.textContent, calm = quiet() || document.body.classList.contains('starting');
  if (had && !text && !calm) ghost(box, [{}, { opacity: 0, translate: '0 10px' }]);
  $('#status').textContent = text; $('#status').className = bad ? 'bad' : '';
  if (text && text !== had && !calm) play_(box, [{ opacity: 0, translate: '0 16px' }, {}], 220);
  if (bad) said = setTimeout(() => say(''), 6000);
}

// a short message, with a button when it can be undone
let after;
const tell = (text, act) => {
  say(text); after = act?.[1];
  if (act) $('#status').insertAdjacentHTML('beforeend', `<button data-do="after">${act[0]}</button>`);
  said = setTimeout(() => say(''), act ? 8000 : 2600);
};

async function play() {
  if (document.body.classList.contains('starting')) return;
  const g = find(s.id);
  if (live.includes(g.id)) { s.view = 'home'; draw(); return; }
  document.body.classList.add('starting');
  scene();
  say('Starting ' + g.name);
  try {
    await invoke('play', { id: g.id, copy: chosen() });
    setTimeout(() => { if (s.after === 'close') invoke('rest'); else { say(''); draw(); } }, 2800);
  } catch (e) {
    say(g.name + ' did not start. ' + e, true);
    draw();
  }
}

/* Looks which games are open, only while you can see the app. */
async function watch() {
  if (document.hidden || document.body.classList.contains('starting')) return;
  const now = await invoke('running').catch(() => live);
  if (now.join() === live.join()) return;
  times = await invoke('times').catch(() => times);
  const changed = live.includes(s.id) !== now.includes(s.id);
  live = now;
  if (!live.includes(stuck)) stuck = null;
  if (s.view === 'find' && !hunt.done) menus(); else draw();
  if (changed && !quiet()) play_($('.play'), [{ scale: 0.92 }, { scale: 1.03 }, { scale: 1 }], 320);
}

/* Pick for me: runs through your games and slows down on one. Any click or key ends it. */
let spinning = 0;
async function spin() {
  leave(); if (s.view !== 'home') { s.view = 'home'; draw(); }
  const l = shown().filter((g) => g.id !== s.id), mine = ++spinning;
  if (!l.length) { say('There is no other game to pick here.', true); return; }
  const goal = l[Math.floor(Math.random() * l.length)], order = shown();
  for (let i = 0, at = order.findIndex((g) => g.id === s.id); i < 14 && !quiet(); i++) {
    pick(order[++at % order.length].id);
    await new Promise((r) => setTimeout(r, 55 + i * i * 0.9));
    if (mine !== spinning) return;
  }
  pick(goal.id); info(); tell(`How about ${goal.name}?`);
  $('.play')?.focus({ preventScroll: true });
}

/* Looks through every disk, then lets you pick what to add. */
let hunting = false;
async function pcScan() {
  const box = $('#art'), title = (t) => `<h2 id="art-title">${t}</h2>`;
  box.innerHTML = `${title('Looking through your PC')}<p id="pc-n" role="status">No new games yet</p><div class="pulse" aria-hidden="true"></div><p id="pc-at"></p><div class="set"><span></span><button class="again" data-do="halt">Stop looking</button></div>`;
  box.showModal(); hunting = true;
  const quit = await window.__TAURI__.event.listen('looking', ({ payload: [dir, n] }) => { if (hunting && $('#pc-at')) { $('#pc-at').textContent = dir; $('#pc-n').textContent = n ? count(n) + ' found' : 'No new games yet'; } });
  let list = [];
  try { list = await invoke('search_pc'); } catch (e) { fail(e); }
  hunting = false; quit();
  if (!box.open) return;
  box.innerHTML = list.length ? `${title(count(list.length) + ' found')}<p>Untick anything that is not a game. Nothing is moved or changed.</p>
    <div class="finds">${list.map((g) => `<label><input type="checkbox" value="${esc(g.dir)}" checked><span><b>${esc(g.name)}</b>${esc(g.dir)}</span><small>${esc(g.file)}</small></label>`).join('')}</div>
    <div class="set"><button class="again" data-do="artdone">Cancel</button><button class="save" data-do="addpc">Add ${count(list.length)}</button></div>`
    : `${title('No new games found')}<p>Every game on this PC that I could recognise is already in your library. If one is missing, use Add another folder.</p><div class="set"><span></span><button class="save" data-do="artdone">Done</button></div>`;
}

/* Asks before anything is deleted. */
function askDelete(note = '', busy = false) {
  const g = find(s.id), c = g.copies[s.copy], off = busy ? 'disabled' : '';
  $('#art').innerHTML = `<h2 id="art-title">Delete ${esc(g.name)}?</h2>
    <div class="doomed"><span class="thumb">${cover(g)}</span><div><p><b>${gb(c.size)}</b></p><p>${esc(c.dir)}</p></div></div>
    <p>The whole folder goes to the Recycle Bin, with any saves inside it. If it is too big for the bin, Windows asks you first, because then it is gone for good.</p>
    <p class="note" role="status">${esc(note)}</p>
    <div class="set"><button class="again" data-do="artdone" autofocus ${off}>Keep it</button><button class="save danger" data-do="trash" ${off}>${busy ? 'Deleting' : 'Delete'}</button></div>`;
}
async function trash() {
  const g = find(s.id), c = g.copies[s.copy];
  askDelete('', true);
  try { await invoke('delete_game', { id: g.id, copy: c.n, dir: c.dir }); } catch (e) { askDelete(String(e)); return; }
  $('#art').close(); s.copy = 0;
  setGames(await invoke('library')); look().catch(() => {});
  tell(g.name + ' was deleted');
}

async function stop() {
  const id = s.id, force = stuck === id;
  closing = id; info();
  try {
    const asked = await invoke('stop', { id, force });
    // a game may ask to save first, so it gets time
    for (let i = 0; asked && i < 10 && live.includes(id); i++) { await new Promise((r) => setTimeout(r, 1000)); await watch(); }
  } catch (e) { fail(e); }
  closing = null; stuck = live.includes(id) ? id : null;
  info();
}

/* Your own cover and banner for a game. */
function artBox(note = '', busy = false) {
  const g = find(s.id), off = busy ? 'disabled' : '';
  $('#art').innerHTML = `<h2 id="art-title">Art for ${esc(g.name)}</h2>
    <div class="pair"><div><div class="frame up">${cover(g)}</div><button class="again" data-do="own" data-id="cover" ${off}>Choose cover</button></div>
      <div><div class="frame">${g.art?.hero ? `<img src="${pic(g, 'scene.jpg')}" alt="">` : 'No banner yet'}</div><button class="again" data-do="own" data-id="banner" ${off}>Choose banner</button></div></div>
    <p>JPG, PNG or WebP. Tall pictures fit the cover and wide ones the banner.</p>
    <p class="note" role="status">${esc(note)}</p>
    <div class="set"><button class="again" data-do="official" ${off}>Use the official art</button><button class="save" data-do="artdone">Done</button></div>`;
}
async function newArt(work, name, args, done) {
  artBox(work, true);
  try { const list = await invoke(name, args); if (list) setGames(list); artBox(list ? done : ''); } catch (e) { artBox(String(e)); }
}

function layout(name) {
  s.layout = name; keep(); draw();
  win.setFullscreen(name === 'console');
}

const change = (key, value) => { s[key] = value; keep(); draw(); };
// filters and search show their result in Library when you are in Settings
const browse = () => { if (s.view === 'settings' || s.view === 'find') { leave(); s.view = 'library'; } };
const fail = (e) => say(e, true);
const chosen = () => find(s.id).copies[s.copy].n;

const unsearch = () => { s.query = $('.search input').value = ''; };
const DO = {
  wipe: () => { unsearch(); draw(); $('.search input').focus(); },
  after: () => { say(''); after?.(); },
  others: () => { s.sort = 'size'; keep(); DO.view('library'); },
  view: (id) => { unsearch(); if (id === 'find' && s.view !== 'find' && !hunt.done) { s.view = id; look().then(start, fail); return; } if (id !== 'find') leave(); s.view = id; draw(); if (id === 'storage' || id === 'find') look().catch(fail); },
  look: (i) => { if (!hunt.done || hunt.wide === +i) return; hunt.wide = +i; choose(i); reveal(); },
  skip: (dir) => { s.skip = s.skip.includes(dir) ? s.skip.filter((x) => x !== dir) : [...s.skip, dir]; s.copy = 0; gather(); keep(); menus(); scene(); reveal(); },
  next: (i) => { const { g, n } = loose()[i]; invoke('next_file', { id: g.id, copy: n }).then(setGames, fail); },
  scan: () => invoke('library').then((list) => { setGames(list); return look(); }).then(start, fail),
  see: () => { DO.view('library'); DO.filter(s.hide.includes('Folder') ? 'All' : 'Folder'); },
  add: () => invoke('add_folder').then((yes) => { if (yes) DO.scan(); }, fail),
  drop: (dir) => invoke('remove_folder', { dir }).then(() => invoke('library')).then((list) => { setGames(list); return look(); }).then(() => tell(dir + ' is forgotten. Your files are still there.')).catch(fail),
  pc: () => pcScan(), halt: () => invoke('halt'),
  addpc: () => { const dirs = all('#art input:checked').map((b) => b.value); invoke('add_games', { dirs }).then(() => { $('#art').close(); s.skip = s.skip.filter((d) => !dirs.includes(d)); keep(); DO.scan(); }, fail); },
  filter: (id) => { browse(); s.filter = id; const l = shown(); if (l.length && !l.includes(find(s.id))) { s.id = l[0].id; s.copy = 0; } draw(); },
  show: (id) => (s.view === 'home' ? pick(id) : DO.enter(id)),
  menu: (id) => { menu = id; if (id === 'more') info(); else menus(); if (!quiet()) { play_($('.pop'), [{ opacity: 0, scale: 0.8 }, { opacity: 1, offset: 0.4 }, { scale: 1 }], 300, { easing: SPRING }); all('.pop .opt').forEach((e, i) => play_(e, [{ opacity: 0, translate: '-14px 0' }, {}], 200, { delay: i * 18, fill: 'backwards' })); } $('.pop button')?.focus(); },
  pin: () => { s.pins = pins().includes(s.id) ? pins().filter((x) => x !== s.id) : [...pins(), s.id]; keep(); draw(); },
  file: () => invoke('next_file', { id: s.id, copy: chosen() }).then((list) => { setGames(list); tell('Now starts with ' + find(s.id).copies[s.copy].file); }, fail),
  shortcut: () => invoke('shortcut', { id: s.id, copy: chosen() }).then(() => tell('Shortcut added to your desktop'), fail),
  uninstall: () => invoke('uninstall', { id: s.id, copy: chosen() }).catch(fail),
  veil: () => { const g = find(s.id); s.skip = [...s.skip, ...g.copies.map((c) => c.dir)]; s.copy = 0; gather(); keep(); draw(); tell(g.name + ' is hidden', ['Undo', () => { DO.unveil(g.id); pick(g.id); }]); },
  unveil: (id) => { const dirs = raw.find((g) => g.id === id).copies.map((c) => c.dir); s.skip = s.skip.filter((d) => !dirs.includes(d)); gather(); keep(); draw(); },
  enter: (id) => { unsearch(); const tile = ['library', 'storage'].includes(s.view) && $(`main :is(.cell, .tile)[data-id="${id}"] :is(.face, .in)`); if (tile) ghost(tile, [{ opacity: 0.9 }, { opacity: 0, scale: 1.35 }], 260); leave(); if (id !== s.id) { s.id = id; s.copy = 0; keep(); } s.view = 'home'; draw(); },
  copy: (i) => { s.copy = +i; info(); const c = find(s.id).copies[i]; tell('Play now starts the ' + c.from.toLowerCase().replace('xbox', 'Xbox') + ' copy'); },
  play: (id) => { if (id && id !== s.id) { s.id = id; s.copy = 0; keep(); } play(); },
  grow: (id) => { s.top = [id, ...tops().filter((t) => t !== id)].slice(0, 3); keep(); draw(); },
  folder: () => invoke('open_folder', { id: s.id, copy: chosen() }).catch(fail),
  set: (id) => change(...id.split(':')),
  icon: (id) => invoke('app_icon', { name: id }).then(() => { change('icon', id); if (!quiet()) play_($('.icons [aria-pressed=true] img'), [{ scale: 0.8 }, { scale: 1 }], 420, { easing: SPRING }); }, fail),
  flip: (id) => change(id, !s[id]),
  hide: (id) => { s.hide = s.hide.includes(id) ? s.hide.filter((x) => x !== id) : [...s.hide, id]; s.filter = 'All'; s.copy = 0; gather(); keep(); draw(); },
  boot: () => invoke('boot', { on: !boot }).then((v) => { boot = v; draw(); }, (e) => say('That could not be changed. ' + e, true)),
  again: () => invoke('library').then((list) => { setGames(list); tell(count(games.length) + ' found'); }, (e) => say('Your games could not be read. ' + e, true)),
  stop, spin, trash,
  remove: () => { askDelete(); $('#art').showModal(); },
  art: () => { artBox(); $('#art').showModal(); },
  artdone: () => $('#art').close(),
  own: (kind) => newArt('Choose a picture', 'change_art', { id: s.id, banner: kind === 'banner' }, 'Your picture is saved.'),
  official: () => newArt('Looking for the official art', 'find_art', { id: s.id }, find(s.id).art?.cover ? 'The official art is back.' : 'Search finished.'),
  console: () => layout('console'), desktop: () => layout('desktop'),
  minimize: () => win.minimize(), maximize: () => win.toggleMaximize(), close: () => win.close()
};
// any click closes an open menu; the button that opened it only closes it
function shut() {
  const was = menu;
  if (was) ghost($('.pop'), [{}, { opacity: 0, scale: 0.97 }]);
  menu = null;
  if (was === 'more') info(); else if (was) menus();
  return was;
}
document.addEventListener('click', (e) => {
  spinning++;
  const b = e.target.closest('[data-do]'), { do: act, id } = b?.dataset || {};
  if (!b && e.target.closest('.pop')) return;
  const was = shut();
  if (b && !(act === 'menu' && was === id)) DO[act](id);
});
$('#art').addEventListener('close', () => { if (hunting) { hunting = false; invoke('halt'); } });
$('#art').addEventListener('change', () => { const b = $('#art [data-do=addpc]'), n = all('#art input:checked').length; if (b) { b.disabled = !n; b.textContent = n ? 'Add ' + count(n) : 'Nothing picked'; } });
$('.search input').addEventListener('input', (e) => { browse(); s.query = e.target.value; const l = shown(); if (l.length && !l.includes(find(s.id))) { s.id = l[0].id; s.copy = 0; } draw(); });
// while the color window is open only the color changes; drawing the page would close it
$('main').addEventListener('input', (e) => { if (e.target.type === 'color') { s.own = e.target.value; s.accent = OWN; keep(); scene(); } });
for (const kind of ['pointerover', 'focusin']) $('main').addEventListener(kind, (e) => { const p = e.target.closest('.panel'); if (p) DO.look(p.dataset.n); });
$('main').addEventListener('change', (e) => { if (e.target.type === 'color') draw(); });
document.addEventListener('keydown', (e) => {
  spinning++;
  if ($('#art').open) return;
  const typing = e.target === $('.search input');
  if (e.ctrlKey && e.key.toLowerCase() === 'f') { e.preventDefault(); $('.search input').select(); return; }
  if (typing && e.key === 'Escape') { e.preventDefault(); if (s.query) DO.wipe(); else e.target.blur(); return; }
  // Enter opens the game you searched for, and plays the one you are on
  if (typing && e.key === 'Enter' && s.query && shown().length) { DO.enter(shown().includes(find(s.id)) ? s.id : shown()[0].id); $('.play')?.focus(); return; }
  if (e.key === 'Enter' && s.view === 'home' && e.target.matches('.entry, .game') && e.target.dataset.id === s.id) { e.preventDefault(); play(); return; }
  if (menu) {
    const l = all('.pop button'), step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
    if (step) { e.preventDefault(); l[(l.indexOf(document.activeElement) + step + l.length) % l.length].focus(); }
    if (e.key === 'Escape') { const was = shut(); $(`[data-do=menu][data-id=${was}]`)?.focus(); }
    if (step || e.key === 'Escape') return;
  }
  if (e.key === 'F11') { e.preventDefault(); layout(s.layout === 'console' ? 'desktop' : 'console'); }
  if (e.key === 'Escape' && s.layout === 'console') layout('desktop');
  const step = { ArrowRight: 1, ArrowLeft: -1, ArrowDown: 1, ArrowUp: -1 }[e.key];
  if (step && s.view === 'home' && e.target.tagName !== 'INPUT') {
    const l = shown(), g = l[l.findIndex((x) => x.id === s.id) + step];
    if (g) { e.preventDefault(); pick(g.id); $(':is(.game, .entry)[aria-pressed=true]').focus({ preventScroll: true }); }
  } else if (step && s.view !== 'home' && e.target.matches('.entry')) {
    const l = all('.entry'), next = l[l.indexOf(e.target) + step];
    if (next) { e.preventDefault(); next.focus(); }
  } else if (step && e.target.matches('.into, .tile')) { e.preventDefault(); steer(e.key.slice(5).toLowerCase()); }
});
document.addEventListener('wheel', (e) => { const r = e.target.closest?.('.row'); if (r) r.scrollLeft += e.deltaY; }, { passive: true });
// a picture that arrives after its tile fades in instead of popping up
document.addEventListener('load', (e) => { if (e.target.matches?.('.tile img, .face img') && !quiet() && performance.now() - drawnAt > 40) play_(e.target, [{ opacity: 0 }, {}], 220); }, true);
let resized;
addEventListener('resize', () => { clearTimeout(resized); resized = setTimeout(() => { if (s.layout === 'desktop' && !document.body.classList.contains('side-' + sideNow())) draw(); else if (s.view === 'storage') page(); }, 150); });
document.addEventListener('contextmenu', (e) => { if (e.target.tagName !== 'INPUT') e.preventDefault(); });

/* Controller. It is only read while one is connected and the app is in front. */
const pad = { on: false, was: null, dir: '', next: 0 };
function steer(dir) {
  const area = $('#art').open ? $('#art') : $('.pop') || document.body, [dx, dy] = { left: [-1, 0], right: [1, 0], up: [0, -1], down: [0, 1] }[dir];
  const now = document.activeElement !== document.body && area.contains(document.activeElement) ? document.activeElement : null;
  const spots = all('button:not(:disabled), input:not([type=search])', area).filter((e) => e !== now && e.checkVisibility({ visibilityProperty: true }) && !e.closest('.wins, .ghost') && !e.matches('.act'));
  let best = now ? null : $('.play', area) || $('main button', area) || spots[0], least = 1 / 0;
  if (now) {
    const a = now.getBoundingClientRect();
    for (const e of spots) {
      const b = e.getBoundingClientRect(), x = b.x + b.width / 2 - a.x - a.width / 2, y = b.y + b.height / 2 - a.y - a.height / 2;
      const ahead = x * dx + y * dy;
      // the gap sideways counts more, so moving along a row stays in the row
      const aside = dx ? Math.max(0, b.top - a.bottom, a.top - b.bottom) : Math.max(0, b.left - a.right, a.left - b.right);
      const score = ahead + aside * 3 + Math.abs(dx ? y : x) * 0.3;
      if (ahead > 4 && score < least) { least = score; best = e; }
    }
  }
  if (!best) return;
  best.focus({ preventScroll: true });
  best.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  if (s.view === 'home' && best.matches('.game, .entry')) pick(best.dataset.id);
}
const PRESS = {
  0: () => { const e = document.activeElement; if (e === document.body || (s.view === 'home' && e.matches('.game, .entry'))) $('.play')?.click(); else e.click(); },
  1: () => { if ($('#art').open) { if (!$('#art [data-do=artdone]')?.disabled) $('#art').close(); } else if (menu) { const was = shut(); $(`[data-do=menu][data-id=${was}]`)?.focus(); } else if (s.view !== 'home') DO.view('home'); },
  2: () => { if (s.view === 'home') $('.dots3')?.click(); },
  3: () => spin(),
  4: () => turnPage(-1), 5: () => turnPage(1)
};
function turnPage(step) { shut(); DO.view(NAV[(NAV.findIndex(([id]) => id === s.view) + step + NAV.length) % NAV.length][0]); }
function readPad() {
  const p = document.hasFocus() && !document.hidden && navigator.getGamepads().find((x) => x?.connected);
  // nothing connected or another window in front: stop reading until that changes
  if (!p) { pad.on = false; pad.was = null; return; }
  requestAnimationFrame(readPad);
  const down = p.buttons.map((b) => b.pressed), [x, y] = p.axes, far = Math.max(Math.abs(x), Math.abs(y)) > 0.55;
  const dir = down[12] ? 'up' : down[13] ? 'down' : down[14] ? 'left' : down[15] ? 'right' : !far ? '' : Math.abs(x) > Math.abs(y) ? (x > 0 ? 'right' : 'left') : y > 0 ? 'down' : 'up';
  // a button still held from the game does not count
  const was = pad.was || down, time = performance.now(), hit = down.findIndex((d, i) => d && !was[i] && (PRESS[i] || i > 11));
  pad.was = down;
  if (document.body.classList.contains('starting')) return;
  if (hit >= 0 || dir) document.documentElement.classList.add('pad');
  if (PRESS[hit]) { if (hit !== 3) spinning++; if (hit === 3 && ($('#art').open || menu)) return; if (hit > 3 && $('#art').open) return; PRESS[hit](); }
  if (dir && (dir !== pad.dir || time > pad.next)) { spinning++; pad.next = time + (dir === pad.dir ? 110 : 380); steer(dir); }
  pad.dir = dir;
}
const wakePad = () => { if (!pad.on) { pad.on = true; readPad(); } };
for (const kind of ['gamepadconnected', 'focus']) addEventListener(kind, wakePad);
addEventListener('pointermove', () => document.documentElement.classList.remove('pad'));

draw();
if (s.layout === 'console') win.setFullscreen(true);
window.__TAURI__.event.listen('library', (e) => setGames(e.payload));
invoke('library').then((list) => { setGames(list); watch(); invoke('times').then((t) => { times = t; draw(); }); }, (e) => say('Your games could not be read. ' + e, true));
invoke('boot').then((v) => { boot = v; if (s.view === 'settings') draw(); });
setInterval(watch, 2500);
document.addEventListener('visibilitychange', watch);
