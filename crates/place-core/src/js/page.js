(() => {
  const live = document.documentElement,
    d = live.cloneNode(true);
  const abs = u => {
    try {
      return new URL(u, document.baseURI).href;
    } catch {
      return u;
    }
  };
  d.querySelectorAll('script,noscript,template,link,base,style,iframe,object,embed,meta[http-equiv]').forEach(
    e => e.remove(),
  );
  for (const e of d.querySelectorAll('*'))
    for (const a of [...e.attributes]) {
      if (a.name.startsWith('on') || /^\s*javascript:/i.test(a.value)) e.removeAttribute(a.name);
      else if (['src', 'href', 'poster'].includes(a.name) && !/^(#|data:)/.test(a.value))
        e.setAttribute(a.name, abs(a.value));
      else if (a.name === 'srcset')
        e.setAttribute(
          'srcset',
          a.value
            .split(/,\s+/)
            .map(p => {
              const [u, ...w] = p.trim().split(/\s+/);
              return [abs(u), ...w].join(' ');
            })
            .join(', '),
        );
    }
  const head = d.querySelector('head') || d.insertBefore(document.createElement('head'), d.firstChild);
  head.insertAdjacentHTML(
    'afterbegin',
    '<meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="script-src \'none\'"><link rel="stylesheet" href="styles.css">',
  );
  return (
    '<!doctype html>\n<!-- Saved from ' + location.href.replace(/--/g, '%2D%2D') + ' -->\n' + d.outerHTML
  );
})();
