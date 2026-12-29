// MindPalace landing page interactions (vanilla ES6, zero dependencies)

const ASSET_VERSION = '0.20.0-r2';

const REDUCED_MOTION = () =>
  window.matchMedia && window.matchMedia('(prefers-reduced-motion: reduce)').matches;

function escapeHtml(value) {
  return String(value)
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
    .replaceAll("'", '&#39;');
}

function initNav() {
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

async function copyText(text, btn) {
  try {
    await navigator.clipboard.writeText(text);
  } catch {
    const ta = document.createElement('textarea');
    ta.value = text;
    ta.style.position = 'fixed';
    ta.style.opacity = '0';
    document.body.appendChild(ta);
    ta.select();
    document.execCommand('copy');
    ta.remove();
  }
  btn.textContent = 'Copied';
  btn.classList.add('is-copied');
  window.setTimeout(() => {
    btn.textContent = 'Copy';
    btn.classList.remove('is-copied');
  }, 1800);
}

function initInstallBar() {
  const modes = Array.from(document.querySelectorAll('.install-mode'));
  const codeEl = document.getElementById('install-code');
  const copyBtn = document.getElementById('install-copy');
  if (!modes.length || !codeEl || !copyBtn) return;

  let activeCmd = codeEl.textContent.trim();

  const selectMode = (btn) => {
    modes.forEach((m) => m.setAttribute('aria-pressed', String(m === btn)));
    activeCmd = btn.dataset.cmd || '';
    codeEl.textContent = activeCmd;
    copyBtn.textContent = 'Copy';
    copyBtn.classList.remove('is-copied');
  };

  modes.forEach((btn) => {
    btn.addEventListener('click', () => selectMode(btn));
  });

  copyBtn.addEventListener('click', () => copyText(activeCmd, copyBtn));
}

function initWorkflowTabs() {
  const tabs = Array.from(document.querySelectorAll('.workflow-tab'));
  if (!tabs.length) return;

  const activate = (tab) => {
    tabs.forEach((t) => {
      const selected = t === tab;
      t.setAttribute('aria-selected', String(selected));
      const panel = document.getElementById(t.getAttribute('aria-controls'));
      if (panel) panel.hidden = !selected;
    });
  };

  tabs.forEach((tab, idx) => {
    tab.addEventListener('click', () => activate(tab));
    tab.addEventListener('keydown', (event) => {
      if (event.key !== 'ArrowRight' && event.key !== 'ArrowLeft') return;
      event.preventDefault();
      const next = (idx + (event.key === 'ArrowRight' ? 1 : -1) + tabs.length) % tabs.length;
      tabs[next].focus();
      activate(tabs[next]);
    });
  });

  document.querySelectorAll('.pane-copy').forEach((btn) => {
    btn.addEventListener('click', () => {
      const cmd = btn.dataset.copyCmd || '';
      if (cmd) copyText(cmd, btn);
    });
  });
}

function renderSlideMarkup(item) {
  const statusLabel = item.status === 'released' ? 'Released' : 'Engine Demo';
  const statusClass = item.status === 'released' ? 'badge-pass' : 'badge-blue';
  const isLandscape = item.imageOrientation === 'landscape';
  const orientClass = isLandscape ? 'is-landscape' : 'is-portrait';
  const imgW = isLandscape ? 1280 : 1080;
  const imgH = isLandscape ? 720 : 2400;
  const specs = [item.dimensions, ...(item.platforms || [])]
    .map((s) => `<span class="meta-token">${escapeHtml(s)}</span>`)
    .join(' <span class="meta-sep" aria-hidden="true">&middot;</span> ');
  const metrics = (item.metrics || [])
    .map((m) => escapeHtml(m))
    .join(' <span class="meta-sep" aria-hidden="true">&middot;</span> ');
  const repro = item.reproCommand
    ? `<pre class="stage-repro"><code>${escapeHtml(item.reproCommand)}</code></pre>`
    : '';
  const links = (item.links || [])
    .map((link, i) => {
      const cls = i === 0 ? 'btn btn-primary btn-sm' : 'btn btn-secondary btn-sm';
      return `<a class="${cls}" href="${escapeHtml(link.url)}" target="_blank" rel="noopener noreferrer">${escapeHtml(link.label)}</a>`;
    })
    .join('');

  return `
    <div class="stage-slide">
      <div class="stage-viewport corner-ticks">
        <span class="tick tick-tl" aria-hidden="true"></span>
        <span class="tick tick-tr" aria-hidden="true"></span>
        <span class="tick tick-bl" aria-hidden="true"></span>
        <span class="tick tick-br" aria-hidden="true"></span>
        <img class="${orientClass}" src="./${escapeHtml(item.image)}?v=${ASSET_VERSION}" alt="${escapeHtml(item.title)} showcase render" width="${imgW}" height="${imgH}" />
      </div>
      <div>
        <div class="stage-meta">
          <span class="badge ${statusClass}">${statusLabel}</span>
          <span class="meta-spec">${specs}</span>
        </div>
        <h3 class="stage-title">${escapeHtml(item.title)}</h3>
        <p class="stage-tagline">${escapeHtml(item.tagline)}</p>
        <p class="stage-desc">${escapeHtml(item.description)}</p>
        <div class="stage-metrics meta-spec meta-spec-pass">${metrics}</div>
        ${repro}
        <div class="stage-actions">${links}</div>
      </div>
    </div>`;
}

async function initSlideshow() {
  const root = document.getElementById('games-slideshow');
  const mount = document.getElementById('stage-slide-mount');
  const dotsEl = document.getElementById('stage-dots');
  const counterEl = document.getElementById('stage-counter');
  const prevBtn = document.getElementById('stage-prev');
  const nextBtn = document.getElementById('stage-next');
  if (!root || !mount || !dotsEl || !prevBtn || !nextBtn) return;

  let items = [];
  try {
    const res = await fetch(`./data/games.json?v=${ASSET_VERSION}`, { cache: 'no-store' });
    if (!res.ok) return;
    const data = await res.json();
    items = Array.isArray(data) ? data.filter((g) => g.featured) : [];
  } catch {
    return;
  }
  if (!items.length) return;

  let index = 0;
  let timer = null;

  const renderDots = () => {
    dotsEl.innerHTML = items
      .map(
        (item, i) =>
          `<button class="stage-dot${i === index ? ' is-active' : ''}" type="button" role="tab" aria-selected="${i === index}" aria-label="Show ${escapeHtml(item.title)}"></button>`
      )
      .join('');
    Array.from(dotsEl.querySelectorAll('.stage-dot')).forEach((dot, i) => {
      dot.addEventListener('click', () => goTo(i));
    });
  };

  const goTo = (nextIdx) => {
    index = (nextIdx + items.length) % items.length;
    mount.innerHTML = renderSlideMarkup(items[index]);
    if (counterEl) {
      counterEl.textContent = `${index + 1} / ${items.length}`;
    }
    if (!REDUCED_MOTION()) {
      const slide = mount.querySelector('.stage-slide');
      if (slide) {
        slide.classList.add('is-entering');
        window.requestAnimationFrame(() => {
          slide.classList.remove('is-entering');
        });
      }
    }
    renderDots();
  };

  const stopAuto = () => {
    if (timer !== null) {
      window.clearInterval(timer);
      timer = null;
    }
  };

  const startAuto = () => {
    stopAuto();
    if (items.length < 2 || REDUCED_MOTION()) return;
    timer = window.setInterval(() => goTo(index + 1), 7000);
  };

  prevBtn.addEventListener('click', () => {
    goTo(index - 1);
    startAuto();
  });
  nextBtn.addEventListener('click', () => {
    goTo(index + 1);
    startAuto();
  });

  root.addEventListener('keydown', (event) => {
    if (event.key === 'ArrowLeft') {
      goTo(index - 1);
      startAuto();
    } else if (event.key === 'ArrowRight') {
      goTo(index + 1);
      startAuto();
    }
  });

  root.addEventListener('mouseenter', stopAuto);
  root.addEventListener('mouseleave', startAuto);
  root.addEventListener('focusin', stopAuto);
  root.addEventListener('focusout', startAuto);

  goTo(0);
  startAuto();
}

function initCratesDirectory() {
  const search = document.getElementById('crates-search');
  const toggle = document.getElementById('crates-toggle');
  const drawer = document.getElementById('crates-drawer');
  const grid = document.getElementById('crates-grid');
  const count = document.getElementById('crates-count');
  if (!search || !toggle || !drawer || !grid || !count) return;

  const cards = Array.from(grid.querySelectorAll('.crate-card'));

  const updateCount = () => {
    const visible = cards.filter((c) => !c.hidden).length;
    count.textContent = `${visible} / ${cards.length}`;
  };

  toggle.addEventListener('click', () => {
    const open = drawer.hidden;
    drawer.hidden = !open;
    toggle.setAttribute('aria-expanded', String(open));
    toggle.textContent = open ? 'Hide Rust packages' : `Browse all ${cards.length} Rust packages`;
  });

  search.addEventListener('input', () => {
    const q = search.value.trim().toLowerCase();
    cards.forEach((card) => {
      const hay = (card.dataset.crate || '').toLowerCase();
      card.hidden = Boolean(q) && !hay.includes(q);
    });
    updateCount();
  });

  updateCount();
}

function initHeroTriptych() {
  const root = document.getElementById('hero-triptych');
  if (!root) return;
  const shots = Array.from(root.querySelectorAll('.hero-shot'));
  const captions = Array.from(document.querySelectorAll('.hero-caption-btn'));
  if (shots.length < 3) return;

  const catalog = shots.map((btn) => {
    const img = btn.querySelector('img');
    return {
      id: btn.dataset.heroId || '',
      src: img ? img.getAttribute('src') || '' : '',
      alt: img ? img.getAttribute('alt') || '' : '',
    };
  });

  let activeId = catalog[0].id;

  const renderOrder = (selectedId) => {
    activeId = selectedId;
    const primary = catalog.find((item) => item.id === selectedId) || catalog[0];
    const others = catalog.filter((item) => item.id !== primary.id);
    const ordered = [primary, ...others];

    shots.forEach((btn, idx) => {
      const item = ordered[idx];
      const img = btn.querySelector('img');
      btn.dataset.heroId = item.id;
      const isPrimary = idx === 0;
      btn.classList.toggle('is-primary', isPrimary);
      btn.classList.toggle('is-active', isPrimary);
      btn.setAttribute('aria-pressed', String(isPrimary));
      if (img) {
        img.setAttribute('src', item.src);
        img.setAttribute('alt', item.alt);
      }
      const labelTitle = captions.find((c) => c.dataset.heroId === item.id)?.querySelector('strong')?.textContent || item.id;
      btn.setAttribute('aria-label', isPrimary ? `Featured preview: ${labelTitle}` : `Preview ${labelTitle}`);
    });

    captions.forEach((cap) => {
      const isActive = cap.dataset.heroId === primary.id;
      cap.classList.toggle('is-active', isActive);
      cap.setAttribute('aria-pressed', String(isActive));
    });
  };

  shots.forEach((btn) => {
    btn.addEventListener('click', () => {
      const id = btn.dataset.heroId || '';
      if (id && id !== activeId) renderOrder(id);
    });
  });

  captions.forEach((cap) => {
    cap.addEventListener('click', () => {
      const id = cap.dataset.heroId || '';
      if (id && id !== activeId) renderOrder(id);
    });
  });
}

function initNavScrollSpy() {
  const links = Array.from(document.querySelectorAll('#primary-nav .nav-link[href^="#"]'));
  if (!links.length) return;

  const sections = links
    .map((link) => {
      const id = (link.getAttribute('href') || '').slice(1);
      const el = id ? document.getElementById(id) : null;
      return el ? { id, el, link } : null;
    })
    .filter(Boolean);
  if (!sections.length) return;

  const setActive = (activeId) => {
    sections.forEach(({ id, link }) => {
      const match = id === activeId;
      link.classList.toggle('is-active', match);
      if (match) {
        link.setAttribute('aria-current', 'location');
      } else {
        link.removeAttribute('aria-current');
      }
    });
  };

  const syncFromScroll = () => {
    const marker = window.scrollY + 140;
    const heroBottom = document.querySelector('.hero')?.getBoundingClientRect().bottom;
    if (typeof heroBottom === 'number' && heroBottom > 180) {
      setActive('');
      return;
    }
    let current = '';
    let bestTop = -Infinity;
    for (const { id, el } of sections) {
      const top = el.offsetTop;
      if (top <= marker && top >= bestTop) {
        bestTop = top;
        current = id;
      }
    }
    setActive(current);
  };

  if ('IntersectionObserver' in window) {
    const observer = new IntersectionObserver(
      () => syncFromScroll(),
      { rootMargin: '-15% 0px -55% 0px', threshold: [0, 0.15, 0.5] }
    );
    sections.forEach(({ el }) => observer.observe(el));
  }

  links.forEach((link) => {
    link.addEventListener('click', () => {
      const id = (link.getAttribute('href') || '').slice(1);
      setActive(id);
    });
  });

  window.addEventListener('hashchange', () => {
    const id = window.location.hash.replace(/^#/, '');
    if (sections.some((s) => s.id === id)) setActive(id);
  });

  window.addEventListener('scroll', syncFromScroll, { passive: true });

  const initial = window.location.hash.replace(/^#/, '');
  if (sections.some((s) => s.id === initial)) {
    setActive(initial);
  } else {
    syncFromScroll();
  }
}

document.addEventListener('DOMContentLoaded', () => {
  initNav();
  initNavScrollSpy();
  initHeroTriptych();
  initInstallBar();
  initWorkflowTabs();
  initSlideshow();
  initCratesDirectory();
});
