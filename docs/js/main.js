/* Karkinos interactions. */
(() => {
  'use strict';
  const reduce = matchMedia('(prefers-reduced-motion: reduce)').matches;
  const dir = 'assets/screenshots/';
  const shots = [
    [dir + 'cargo-pipeline.svg', 'Cargo pipeline and run controls'],
    [dir + 'code-actions.svg', 'LSP actions and auto-imports'],
    [dir + 'inlay-hints.svg', 'Inlay hints and inferred types'],
    [dir + 'dap-debugger.svg', 'DAP debugger with breakpoints'],
    [dir + 'terminal-pty.svg', 'PTY terminal with ANSI']
  ];
  let fadeTimer = 0;
  let seq = 0;
  const switchScreenshot = (index) => {
    const tabs = document.querySelectorAll('.showcase-tab');
    const shot = shots[index];
    if (!tabs.length || !shot) return;
    tabs.forEach((tab, i) => {
      const on = i === index;
      tab.classList.toggle('active', on);
      tab.setAttribute('aria-selected', on);
      tab.setAttribute('tabindex', on ? '0' : '-1');
    });
    const img = document.getElementById('showcase-img');
    if (!img) return;
    const token = ++seq;
    clearTimeout(fadeTimer);
    if (reduce) {
      img.src = shot[0];
      img.alt = shot[1];
      return;
    }
    img.style.transition = 'opacity 180ms ease';
    img.style.opacity = '0';
    fadeTimer = setTimeout(() => {
      if (token !== seq) return;
      img.src = shot[0];
      img.alt = shot[1];
      img.style.opacity = '1';
    }, 180);
  };
  document.querySelectorAll('[role="tablist"]').forEach((list) => {
    list.addEventListener('keydown', (event) => {
      const tabs = [...list.querySelectorAll('.showcase-tab')];
      if (!tabs.length) return;
      let at = tabs.indexOf(document.activeElement);
      if (at < 0) at = tabs.findIndex((tab) => (
        tab.getAttribute('aria-selected') === 'true' || tab.classList.contains('active')
      ));
      if (at < 0) at = 0;
      let next = -1;
      if (event.key === 'ArrowRight') next = (at + 1) % tabs.length;
      else if (event.key === 'ArrowLeft') next = (at - 1 + tabs.length) % tabs.length;
      else if (event.key === 'Home') next = 0;
      else if (event.key === 'End') next = tabs.length - 1;
      if (next < 0) return;
      event.preventDefault();
      switchScreenshot(next);
      tabs[next].focus();
    });
  });
  const header = document.getElementById('site-header');
  const onScroll = () => {
    if (header) header.classList.toggle('is-scrolled', scrollY > 24);
  };
  addEventListener('scroll', onScroll, { passive: true });
  onScroll();
  const links = [...document.querySelectorAll('.primary-nav a[href^="#"]')];
  if ('IntersectionObserver' in window && links.length) {
    const byId = {};
    links.forEach((link) => {
      byId[link.getAttribute('href').slice(1)] = link;
    });
    const spy = new IntersectionObserver((entries) => {
      entries.forEach((entry) => {
        const link = byId[entry.target.id];
        if (!link || !entry.isIntersecting) return;
        links.forEach((item) => item.removeAttribute('aria-current'));
        link.setAttribute('aria-current', 'location');
      });
    }, { rootMargin: '-45% 0px -50% 0px', threshold: 0 });
    ['features', 'benchmarks', 'extensions', 'downloads'].forEach((id) => {
      const section = document.getElementById(id);
      if (section) spy.observe(section);
    });
  }
  const toggle = document.querySelector('.nav-toggle');
  const panel = document.getElementById('primary-nav');
  if (toggle && panel) {
    const setOpen = (open) => {
      toggle.setAttribute('aria-expanded', open ? 'true' : 'false');
      panel.classList.toggle('is-open', open);
    };
    toggle.addEventListener('click', () => setOpen(toggle.getAttribute('aria-expanded') !== 'true'));
    document.addEventListener('keydown', (event) => {
      if (event.key === 'Escape' && panel.classList.contains('is-open')) {
        setOpen(false);
        toggle.focus();
      }
    });
    panel.addEventListener('click', (event) => {
      if (event.target.closest('a')) setOpen(false);
    });
    const desktop = matchMedia('(min-width: 768px)');
    const close = () => { if (desktop.matches) setOpen(false); };
    if (desktop.addEventListener) desktop.addEventListener('change', close);
  }
  const editor = document.querySelector('.editor-mockup');
  if (editor) editor.classList.add('is-ready');
  const showCopied = (label) => {
    if (!label) return;
    const button = label.closest('button');
    const original = label.dataset.label || label.textContent;
    label.dataset.label = original;
    label.textContent = 'Copied';
    if (!button) return;
    button.classList.add('is-copied');
    clearTimeout(button.copyTimer);
    button.copyTimer = setTimeout(() => {
      label.textContent = original;
      button.classList.remove('is-copied');
    }, 2000);
  };
  const fallbackCopy = (text, label) => {
    const area = document.createElement('textarea');
    area.value = text;
    area.setAttribute('readonly', '');
    area.style.position = 'fixed';
    area.style.top = '-1000px';
    area.style.left = '-1000px';
    document.body.appendChild(area);
    area.select();
    let copied = false;
    try { copied = document.execCommand('copy'); } catch { copied = false; }
    document.body.removeChild(area);
    if (copied) showCopied(label);
  };
  const copyCommand = (elementId, labelId) => {
    const source = document.getElementById(elementId);
    if (!source) return;
    const text = (source.innerText || source.textContent || '').trim();
    if (!text) return;
    const label = document.getElementById(labelId);
    if (navigator.clipboard && isSecureContext) {
      navigator.clipboard.writeText(text)
        .then(() => showCopied(label)).catch(() => fallbackCopy(text, label));
    } else {
      fallbackCopy(text, label);
    }
  };
  const copyCargoCommand = () => copyCommand('cargo-command', 'copy-text');
  window.switchScreenshot = switchScreenshot;
  window.copyCommand = copyCommand;
  window.copyCargoCommand = copyCargoCommand;
})();
