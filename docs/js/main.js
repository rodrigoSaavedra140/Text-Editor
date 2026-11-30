(() => {
  'use strict';
  const $ = (s, r = document) => r.querySelector(s);
  const $$ = (s, r = document) => [...r.querySelectorAll(s)];
  const reduce = matchMedia('(prefers-reduced-motion: reduce)').matches;
  const dir = 'assets/screenshots/';
  const shots = [
    [dir + 'cargo-pipeline.svg', 'Cargo pipeline and run controls'],
    [dir + 'code-actions.svg', 'LSP actions and auto-imports'],
    [dir + 'inlay-hints.svg', 'Inlay hints and inferred types'],
    [dir + 'dap-debugger.svg', 'DAP debugger with breakpoints'],
    [dir + 'terminal-pty.svg', 'PTY terminal with ANSI']
  ];
  let fadeTimer = 0, seq = 0;

  const switchScreenshot = (index) => {
    const tabs = $$('.showcase-tab'), shot = shots[index];
    if (!tabs.length || !shot) return;
    tabs.forEach((tab, i) => {
      const on = i === index;
      tab.classList.toggle('active', on);
      tab.setAttribute('aria-selected', on);
      tab.setAttribute('tabindex', on ? '0' : '-1');
    });
    const img = $('#showcase-img');
    if (!img) return;
    const token = ++seq;
    clearTimeout(fadeTimer);
    if (reduce) { img.src = shot[0]; img.alt = shot[1]; return; }
    img.style.transition = 'opacity 180ms ease';
    img.style.opacity = '0';
    fadeTimer = setTimeout(() => {
      if (token !== seq) return;
      const reveal = () => { if (token === seq) img.style.opacity = '1'; };
      img.onload = img.onerror = reveal;
      img.src = shot[0];
      img.alt = shot[1];
      if (img.complete) reveal();
      else setTimeout(reveal, 260);
    }, 180);
  };

  $$('[role="tablist"]').forEach((list) => {
    list.addEventListener('keydown', (e) => {
      const tabs = $$('.showcase-tab', list);
      if (!tabs.length) return;
      let at = tabs.indexOf(document.activeElement);
      if (at < 0) at = Math.max(0, tabs.findIndex((t) => t.getAttribute('aria-selected') === 'true'));
      const k = e.key;
      const next = k === 'ArrowRight' ? (at + 1) % tabs.length
        : k === 'ArrowLeft' ? (at - 1 + tabs.length) % tabs.length
        : k === 'Home' ? 0 : k === 'End' ? tabs.length - 1 : -1;
      if (next < 0) return;
      e.preventDefault();
      switchScreenshot(next);
      tabs[next].focus();
    });
  });

  const header = $('#site-header');
  const links = $$('.primary-nav a[href^="#"]');
  const sections = ['features', 'benchmarks', 'extensions', 'downloads']
    .map((id) => ({ el: $('#' + id), link: links.find((a) => a.getAttribute('href') === '#' + id) }))
    .filter((s) => s.el && s.link);

  let raf = 0;
  const syncScroll = () => {
    raf = 0;
    if (header) header.classList.toggle('is-scrolled', scrollY > 24);
    if (!sections.length) return;
    const atBottom = scrollY + innerHeight >= document.documentElement.scrollHeight - 40;
    let active = atBottom ? sections[sections.length - 1] : null;
    if (!active) {
      for (const s of sections) if (s.el.getBoundingClientRect().top <= 160) active = s;
    }
    sections.forEach((s) => {
      if (s === active) s.link.setAttribute('aria-current', 'location');
      else s.link.removeAttribute('aria-current');
    });
  };
  const onScroll = () => { if (!raf) raf = requestAnimationFrame(syncScroll); };
  addEventListener('scroll', onScroll, { passive: true });
  addEventListener('resize', onScroll, { passive: true });
  syncScroll();

  const toggle = $('.nav-toggle'), panel = $('#primary-nav');
  if (toggle && panel) {
    const setOpen = (open) => {
      toggle.setAttribute('aria-expanded', String(open));
      panel.classList.toggle('is-open', open);
      if (header) header.classList.toggle('menu-open', open);
    };
    toggle.addEventListener('click', () => setOpen(toggle.getAttribute('aria-expanded') !== 'true'));
    document.addEventListener('click', (e) => {
      if (panel.classList.contains('is-open') && header && !header.contains(e.target)) setOpen(false);
    });
    document.addEventListener('keydown', (e) => {
      if (e.key === 'Escape' && panel.classList.contains('is-open')) { setOpen(false); toggle.focus(); }
    });
    panel.addEventListener('click', (e) => { if (e.target.closest('a')) setOpen(false); });
    const desktop = matchMedia('(min-width: 768px)');
    if (desktop.addEventListener) desktop.addEventListener('change', () => { if (desktop.matches) setOpen(false); });
  }

  const editor = $('.editor-mockup');
  if (editor) editor.classList.add('is-ready');

  const showCopied = (label) => {
    if (!label) return;
    const btn = label.closest('button');
    const orig = label.dataset.label || label.textContent;
    label.dataset.label = orig;
    label.textContent = 'Copied';
    if (!btn) return;
    btn.classList.add('is-copied');
    clearTimeout(btn.copyTimer);
    btn.copyTimer = setTimeout(() => { label.textContent = orig; btn.classList.remove('is-copied'); }, 2000);
  };

  const fallbackCopy = (text, label) => {
    const area = document.createElement('textarea');
    area.value = text;
    area.setAttribute('readonly', '');
    area.style.cssText = 'position:fixed;top:-1000px;left:-1000px';
    document.body.appendChild(area);
    area.select();
    let ok = false;
    try { ok = document.execCommand('copy'); } catch {}
    document.body.removeChild(area);
    if (ok) showCopied(label);
  };

  const copyCommand = (elementId, labelId) => {
    const src = $('#' + elementId);
    const text = (src && (src.innerText || src.textContent) || '').trim();
    if (!text) return;
    const label = $('#' + labelId);
    if (navigator.clipboard && isSecureContext) {
      navigator.clipboard.writeText(text).then(() => showCopied(label)).catch(() => fallbackCopy(text, label));
    } else fallbackCopy(text, label);
  };

  window.switchScreenshot = switchScreenshot;
  window.copyCommand = copyCommand;
  window.copyCargoCommand = () => copyCommand('cargo-command', 'copy-text');
})();
