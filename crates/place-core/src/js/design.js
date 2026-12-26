(() => {
  const count = () => {
    const m = new Map();
    return {
      add: (k, n = 1) => k && m.set(k, (m.get(k) || 0) + n),
      top: n =>
        [...m]
          .sort((a, b) => b[1] - a[1])
          .slice(0, n)
          .map(x => x[0]),
    };
  };
  const cv = document.createElement('canvas').getContext('2d', { willReadFrequently: true });
  const hex = c => {
    if (!c || c === 'transparent') return '';
    cv.clearRect(0, 0, 1, 1);
    cv.fillStyle = '#000';
    cv.fillStyle = c;
    cv.fillRect(0, 0, 1, 1);
    const [r, g, b, a] = cv.getImageData(0, 0, 1, 1).data;
    if (a < 8) return '';
    const h = '#' + [r, g, b].map(v => v.toString(16).padStart(2, '0')).join('');
    return a < 250 ? h + ' / ' + Math.round(a / 2.55) + '%' : h;
  };
  const bg = count(),
    fg = count(),
    border = count(),
    font = count(),
    radius = count(),
    shadow = count(),
    space = count(),
    grad = count(),
    blur = count(),
    type = new Map();
  for (const e of [...document.body.querySelectorAll('*')].slice(0, 6000)) {
    const r = e.getBoundingClientRect();
    if (!r.width || !r.height) continue;
    const s = getComputedStyle(e);
    if (s.visibility === 'hidden') continue;
    bg.add(hex(s.backgroundColor), Math.sqrt(r.width * r.height));
    if (s.backgroundImage.includes('gradient')) grad.add(s.backgroundImage.slice(0, 300));
    if (parseFloat(s.borderTopWidth)) border.add(hex(s.borderTopColor));
    if (s.borderTopLeftRadius !== '0px') radius.add(s.borderTopLeftRadius);
    if (s.boxShadow !== 'none') shadow.add(s.boxShadow.slice(0, 300));
    if (s.backdropFilter && s.backdropFilter !== 'none') blur.add(s.backdropFilter);
    for (const p of [s.paddingTop, s.paddingLeft, s.rowGap]) if (/^\d/.test(p) && p !== '0px') space.add(p);
    const text = [...e.childNodes]
      .filter(n => n.nodeType === 3)
      .map(n => n.data.trim())
      .join(' ')
      .trim();
    if (!text) continue;
    fg.add(hex(s.color), text.length);
    font.add(s.fontFamily.split(',')[0].replace(/["']/g, '').trim(), text.length);
    const k = [s.fontSize, s.fontWeight, s.lineHeight, s.letterSpacing].join('|');
    if (!type.has(k))
      type.set(k, {
        size: s.fontSize,
        weight: s.fontWeight,
        lineHeight: s.lineHeight,
        letterSpacing: s.letterSpacing,
        tag: e.tagName.toLowerCase(),
        example: text.slice(0, 60),
      });
  }
  const vars = {},
    root = getComputedStyle(document.documentElement);
  for (const n of [...root].filter(n => n.startsWith('--')).slice(0, 200))
    vars[n] = root.getPropertyValue(n).trim().slice(0, 120);
  return {
    url: location.href,
    viewport: innerWidth + 'x' + innerHeight,
    pageBackground:
      hex(getComputedStyle(document.body).backgroundColor) || hex(root.backgroundColor) || '#ffffff',
    fonts: font.top(6),
    textColors: fg.top(8),
    backgrounds: bg.top(8),
    borders: border.top(5),
    gradients: grad.top(5),
    typeScale: [...type.values()].sort((a, b) => parseFloat(b.size) - parseFloat(a.size)).slice(0, 14),
    radii: radius.top(6),
    shadows: shadow.top(5),
    blurs: blur.top(3),
    spacing: space.top(10),
    cssVariables: vars,
  };
})();
