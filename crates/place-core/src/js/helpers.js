(() => {
  const wait = ms => new Promise(r => setTimeout(r, ms));
  const hide = e => e.style.setProperty('display', 'none', 'important');
  const known =
    '#onetrust-consent-sdk,#CybotCookiebotDialog,.cky-consent-container,#usercentrics-root,.osano-cm-window,#hs-eu-cookie-confirmation,.cc-window,#didomi-host,.qc-cmp2-container,[id^="sp_message_container"],#hubspot-messages-iframe-container,.intercom-lightweight-app,#intercom-container,.crisp-client,#drift-widget-container,#tidio-chat,#chat-widget-container,.grecaptcha-badge';
  const chatty =
    /chat|messenger|whatsapp|popup|pop-up|newsletter|subscribe|cookie|consent|gdpr|toast|feedback/;
  const closes =
    /^(close|dismiss|cerrar|no,? thanks|no,? gracias|not now|ahora no|maybe later|skip|×|✕|✖|x)$/i;
  const tried = new WeakSet();
  const closeButton = e =>
    [
      ...e.querySelectorAll(
        'button,[role="button"],a,[class*="close" i],[aria-label*="close" i],[aria-label*="cerrar" i]',
      ),
    ].find(b => {
      const r = b.getBoundingClientRect();
      // A real link would leave the page.
      if (
        !r.width ||
        tried.has(b) ||
        (b.tagName === 'A' && /^(https?:|\/)/.test(b.getAttribute('href') || ''))
      )
        return false;
      const name = (b.getAttribute('aria-label') || b.title || b.innerText || '').trim();
      return (
        closes.test(name) ||
        /\bclose\b|dismiss/i.test(name.slice(0, 40)) ||
        (!name && /close|dismiss/i.test(b.className?.baseVal ?? b.className))
      );
    });
  const clean = async () => {
    document.querySelectorAll(known).forEach(hide);
    const W = innerWidth,
      H = innerHeight,
      all = (document.body.innerText || '').length;
    let closed = false;
    for (const e of document.querySelectorAll('body *')) {
      const s = getComputedStyle(e);
      const dialog = e.matches('dialog[open],[aria-modal="true"]');
      if (
        (s.position !== 'fixed' && !dialog) ||
        s.display === 'none' ||
        s.visibility === 'hidden' ||
        +s.opacity < 0.02
      )
        continue;
      const r = e.getBoundingClientRect();
      if (r.width < 2 || r.height < 2 || r.bottom <= 0 || r.right <= 0 || r.top >= H || r.left >= W) continue;
      const z = parseInt(s.zIndex) || 0;
      const text = (e.innerText || '').trim(),
        low = text.toLowerCase();
      const name = (
        e.id +
        ' ' +
        (e.className?.baseVal ?? e.className) +
        ' ' +
        (e.getAttribute('aria-label') || '') +
        ' ' +
        (e.title || '')
      ).toLowerCase();
      const cookies =
        /cookie|consent|gdpr/.test(name) ||
        (text.length < 900 &&
          /cookies?/.test(low) &&
          /accept|agree|allow|reject|got it|aceptar|rechazar/.test(low));
      const middle = r.left < W / 2 && r.right > W / 2 && r.top < H / 2 && r.bottom > H / 2;
      // The page itself can live in a fixed box, and backgrounds sit behind or ignore the mouse.
      const alone =
        document.documentElement.scrollHeight < H * 1.2 && all - text.length < 80 && e.tagName !== 'IFRAME';
      const page = !dialog && (alone || (text.length > 200 && text.length > all * 0.4));
      const over = middle && !page && (dialog || (z > 0 && s.pointerEvents !== 'none'));
      const corner =
        !middle &&
        r.top > 90 &&
        r.height < H * 0.8 &&
        r.width < W * 0.5 &&
        z > 0 &&
        (e.tagName === 'IFRAME' || e.querySelector('iframe') || chatty.test(name) || closeButton(e));
      if (!cookies && !over && !corner) continue;
      if (over && !cookies) {
        const b = closeButton(e);
        if (b) {
          tried.add(b);
          b.click();
          closed = true;
          continue;
        }
      }
      hide(e);
      closed = true;
    }
    if (closed) {
      await wait(350);
      for (const e of [document.documentElement, document.body])
        if (/hidden|clip/.test(getComputedStyle(e).overflowY))
          e.style.setProperty('overflow', 'visible', 'important');
      if (getComputedStyle(document.body).position === 'fixed')
        document.body.style.setProperty('position', 'static', 'important');
      // Whatever did not close by its own button.
      for (const e of document.querySelectorAll('dialog[open],[aria-modal="true"]')) {
        const r = e.getBoundingClientRect();
        if (r.width && r.top < H && r.bottom > 0 && !closeButton(e)) hide(e);
      }
    }
    return closed;
  };
  // Forms and trackers some builders leave below the footer.
  const footerEnd = () => {
    const f = [...document.querySelectorAll('footer,[role="contentinfo"],[data-elementor-type="footer"]')]
      .filter(e => e.offsetHeight)
      .pop();
    if (!f) return;
    const end = f.getBoundingClientRect().bottom + scrollY;
    if (end < document.documentElement.scrollHeight * 0.6) return;
    for (const e of document.querySelectorAll('iframe'))
      if (
        e.offsetHeight &&
        getComputedStyle(e).position === 'static' &&
        e.getBoundingClientRect().top + scrollY >= end - 1
      )
        hide(e);
  };
  const height = () => Math.max(document.documentElement.scrollHeight, document.body.scrollHeight);
  let bars = [];
  const put = (e, k, v) => {
    bars.push([e, k, e.style.getPropertyValue(k), e.style.getPropertyPriority(k)]);
    e.style.setProperty(k, v, 'important');
  };
  window.__uiplace = {
    clean,
    height,
    // Menus that follow the scroll appear once, in the first screen.
    async go(y) {
      document.documentElement.style.setProperty('scroll-behavior', 'auto', 'important');
      // Effects often start only when a part is well inside the screen, so pass it first.
      window.scrollTo(0, y + 300);
      await wait(150);
      window.scrollTo(0, y);
      await wait(120);
      await clean();
      footerEnd();
      // Side columns that follow the scroll stay where they start, or every screen repeats them.
      for (const e of document.querySelectorAll('body *')) {
        if (getComputedStyle(e).position !== 'sticky') continue;
        const r = e.getBoundingClientRect();
        if (r.height >= 220 && r.width < innerWidth * 0.45) {
          put(e, 'position', 'relative');
          put(e, 'inset', 'auto');
        }
      }
      if (y > 0)
        for (const e of document.querySelectorAll('body *')) {
          const p = getComputedStyle(e).position;
          if (p !== 'fixed' && p !== 'sticky') continue;
          const r = e.getBoundingClientRect();
          if (r.height && r.height < 220 && (r.top < 60 || p === 'fixed') && !bars.some(b => b[0] === e))
            put(e, 'visibility', 'hidden');
        }
      return { y: scrollY };
    },
    async top() {
      for (const [e, k, v, p] of bars) v ? e.style.setProperty(k, v, p) : e.style.removeProperty(k);
      bars = [];
      window.scrollTo(0, 0);
      await wait(300);
      await clean();
    },
    // Fonts and the pictures on screen.
    async ready() {
      const seen = [...document.images].filter(i => {
        const r = i.getBoundingClientRect();
        return !i.complete && r.bottom > 0 && r.top < innerHeight;
      });
      await Promise.race([
        Promise.all([
          document.fonts.ready,
          ...seen.map(
            i =>
              new Promise(r => {
                i.onload = i.onerror = r;
              }),
          ),
        ]),
        wait(3000),
      ]);
    },
    // Ends what is still moving and shows what waited for an effect that never came.
    async finish() {
      let changed = await clean();
      for (const a of document.getAnimations()) {
        try {
          if (a.playState === 'running' && a.effect.getComputedTiming().endTime !== Infinity) {
            a.finish();
            changed = true;
          }
        } catch {}
      }
      for (const e of document.querySelectorAll(
        '.elementor-invisible,[data-aos],.wow,[class*="reveal" i],[class*="fade-" i],[class*="animate-on" i],[data-animate],[data-w-id],[data-framer-appear-id]',
      )) {
        const r = e.getBoundingClientRect(),
          s = getComputedStyle(e);
        if (
          r.bottom < 0 ||
          r.top > innerHeight ||
          r.width < 20 ||
          r.height < 10 ||
          /absolute|fixed/.test(s.position)
        )
          continue;
        if (s.visibility !== 'hidden' && +s.opacity > 0.05) continue;
        if (e.parentElement && getComputedStyle(e.parentElement).visibility === 'hidden') continue;
        e.classList.remove('elementor-invisible');
        for (const [k, v] of [
          ['visibility', 'visible'],
          ['opacity', '1'],
          ['transform', 'none'],
          ['transition', 'none'],
        ])
          e.style.setProperty(k, v, 'important');
        changed = true;
      }
      return changed;
    },
  };
})();
