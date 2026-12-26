// Agents also run this in other browsers, as one expression: it ends without a semicolon.
(async () => {
  const wait = ms => new Promise(r => setTimeout(r, ms));
  for (let y = 0; y < Math.min(document.documentElement.scrollHeight, 24000); y += 800) {
    scrollTo(0, y);
    await wait(90);
  }
  await wait(500);
  const m = n => document.querySelector(`meta[property="${n}"],meta[name="${n}"]`)?.content || '';
  const host = location.hostname,
    seen = new Set(),
    images = [];
  const key = u => (/pinimg|project_modules/.test(u) ? u.split('/').pop() : u.split('?')[0]);
  const push = (url, w, h, alt) => {
    if (!url || !/^https?:/.test(url) || /\.svg(\?|$)/.test(url) || seen.has(key(url))) return;
    seen.add(key(url));
    images.push({ url, w, h, alt: (alt || '').slice(0, 200) });
  };
  const pin = /pinterest|pin\.it/.test(host),
    behance = /behance/.test(host),
    dribbble = /dribbble/.test(host);
  if (pin) push(m('og:image') || m('twitter:image'), 0, 0, m('og:description'));
  for (const i of document.images) {
    const set = (i.srcset || '')
      .split(/,\s+/)
      .map(p => p.trim().split(/\s+/))
      .filter(p => p[0])
      .map(p => [p[0], parseFloat(p[1]) || 1])
      .sort((a, b) => b[1] - a[1]);
    const url = set.length ? new URL(set[0][0], location.href).href : i.currentSrc || i.src;
    const r = i.getBoundingClientRect(),
      w = Math.max(i.naturalWidth, r.width),
      h = Math.max(i.naturalHeight, r.height);
    if (
      behance
        ? !/project_modules/.test(url)
        : dribbble
          ? !/userupload|\/shots\//.test(url) || r.width < 500
          : w < 300 || h < 200
    )
      continue;
    push(url, w, h, i.alt);
  }
  const author = behance
    ? document.querySelector('a[class*="UserInfo"],a[class*="ownerName"],[class*="Project-owner"] a')
        ?.innerText || ''
    : m('author') || m('pinterestapp:pinner');
  return {
    title: (m('og:title') || document.title).replace(/\s*(::|on|\|)\s*(Behance|Pinterest|Dribbble)\s*$/i, ''),
    author: /^https?:/.test(author) ? '' : author.split('\n')[0],
    images,
  };
})()
