// MindPalace /games/ showcase loader and filter pills (vanilla ES6)

const ASSET_VERSION = '0.20.0-r2';

const SUBMIT_GAME_URL =
  'https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/issues/new?labels=showcase&title=Showcase%3A+%5BGame+Title%5D&body=**Game+Title%3A**+%0A**Status%3A**+Released+%2F+Playable+Demo%0A**Platforms%3A**+Android+%2F+Web%0A**Dimensions%3A**+2D+%2F+3D%0A**Scripting%3A**+JSON+Scene+%2F+Rust+%2F+Luau%0A**Link%3A**+%0A**Short+Description%3A**+%0A**Screenshot+(attach+below)%3A**+';

function escapeHtml(value) {
  return String(value)
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
    .replaceAll("'", '&#39;');
}

function initGamesNav() {
  const toggle = document.querySelector('.nav-toggle');
  const nav = document.getElementById('primary-nav');
  if (!toggle || !nav) return;

  const setOpen = (open) => {
    toggle.setAttribute('aria-expanded', String(open));
    nav.classList.toggle('is-open', open);
  };

  toggle.addEventListener('click', () => {
    setOpen(toggle.getAttribute('aria-expanded') !== 'true');
  });

  nav.querySelectorAll('a').forEach((link) => {
    link.addEventListener('click', () => setOpen(false));
  });

  document.addEventListener('keydown', (event) => {
    if (event.key === 'Escape') setOpen(false);
  });

  document.addEventListener('click', (event) => {
    if (!nav.classList.contains('is-open')) return;
    if (!nav.contains(event.target) && !toggle.contains(event.target)) {
      setOpen(false);
    }
  });
}

function matchesFilter(game, filter) {
  if (filter === 'all') return true;
  if (filter === 'released') return game.status === 'released';
  if (filter === 'demo') return game.status === 'demo';
  const platforms = (game.platforms || []).map((p) => p.toLowerCase());
  if (filter === 'android') return platforms.includes('android');
  if (filter === 'web') return platforms.includes('web');
  const dims = (game.dimensions || '').toLowerCase();
  if (filter === '2d') return dims.includes('2d');
  if (filter === '3d') return dims.includes('3d');
  return true;
}

function renderGameCard(game) {
  const statusLabel = game.status === 'released' ? 'Released' : 'Engine Demo';
  const statusClass = game.status === 'released' ? 'badge-pass' : 'badge-blue';
  const isLandscape = game.imageOrientation === 'landscape';
  const orientClass = isLandscape ? 'is-landscape' : 'is-portrait';
  const imgW = isLandscape ? 1280 : 1080;
  const imgH = isLandscape ? 720 : 2400;
  const specs = [game.dimensions, ...(game.platforms || [])]
    .map((s) => `<span class="meta-token">${escapeHtml(s)}</span>`)
    .join(' <span class="meta-sep" aria-hidden="true">&middot;</span> ');
  const metrics = (game.metrics || [])
    .map((m) => escapeHtml(m))
    .join(' <span class="meta-sep" aria-hidden="true">&middot;</span> ');
  const repro = game.reproCommand
    ? `<pre class="game-card-cmd"><code>${escapeHtml(game.reproCommand)}</code></pre>`
    : '';
  const links = (game.links || [])
    .map((link, i) => {
      const cls = i === 0 ? 'btn btn-primary btn-sm' : 'btn btn-secondary btn-sm';
      return `<a class="${cls}" href="${escapeHtml(link.url)}" target="_blank" rel="noopener noreferrer">${escapeHtml(link.label)}</a>`;
    })
    .join('');

  return `
    <article class="game-card">
      <div class="game-card-media">
        <img class="${orientClass}" src="../${escapeHtml(game.image)}?v=${ASSET_VERSION}" alt="${escapeHtml(game.title)} showcase render" width="${imgW}" height="${imgH}" loading="lazy" />
      </div>
      <div class="game-card-body">
        <div class="stage-meta">
          <span class="badge ${statusClass}">${statusLabel}</span>
          <span class="meta-spec">${specs}</span>
        </div>
        <h2>${escapeHtml(game.title)}</h2>
        <p>${escapeHtml(game.description)}</p>
        <div class="meta-spec meta-spec-pass">${metrics}</div>
        ${repro}
        <div class="game-card-actions">${links}</div>
      </div>
    </article>`;
}

function renderSubmitCard() {
  return `
    <article class="submit-card">
      <span class="badge badge-blue">Open Submissions</span>
      <h2>Share your game</h2>
      <p>Shipped a title or built a playable prototype with MindPalace? Open a showcase issue and get featured here.</p>
      <a class="btn btn-primary btn-sm" href="${SUBMIT_GAME_URL}" target="_blank" rel="noopener noreferrer">Submit your game &rarr;</a>
    </article>`;
}

async function initGamesShowcase() {
  const grid = document.getElementById('games-grid');
  const filterBar = document.getElementById('games-filters');
  if (!grid || !filterBar) return;

  let games = [];
  try {
    const res = await fetch(`../data/games.json?v=${ASSET_VERSION}`, { cache: 'no-store' });
    if (!res.ok) return;
    const data = await res.json();
    games = Array.isArray(data) ? data : [];
  } catch {
    return;
  }

  const pills = Array.from(filterBar.querySelectorAll('.filter-pill'));

  const render = (filter) => {
    const filtered = games.filter((g) => matchesFilter(g, filter));
    if (!filtered.length) {
      grid.innerHTML = `
        <div class="games-empty">
          <p>First public releases are on the way &mdash; built a game with MindPalace? Be one of the first featured here.</p>
          <a class="btn btn-primary btn-sm" href="${SUBMIT_GAME_URL}" target="_blank" rel="noopener noreferrer">Submit your game &rarr;</a>
        </div>`;
      return;
    }
    grid.innerHTML = filtered.map(renderGameCard).join('') + renderSubmitCard();
  };

  pills.forEach((pill) => {
    pill.addEventListener('click', () => {
      pills.forEach((p) => p.setAttribute('aria-pressed', String(p === pill)));
      render(pill.dataset.filter || 'all');
    });
  });

  render('all');
}

document.addEventListener('DOMContentLoaded', () => {
  initGamesNav();
  initGamesShowcase();
});
