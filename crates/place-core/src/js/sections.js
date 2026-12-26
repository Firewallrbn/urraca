(() => {
  const W = innerWidth,
    out = [];
  const visit = (e, depth) => {
    for (const c of e.children) {
      const r = c.getBoundingClientRect(),
        s = getComputedStyle(c);
      if (s.display === 'none' || s.visibility === 'hidden' || s.position === 'fixed') continue;
      if (r.width < W * 0.6 || r.height < 180) {
        if (s.display === 'contents') visit(c, depth);
        continue;
      }
      const named = /^(SECTION|FOOTER|ARTICLE)$/.test(c.tagName);
      if (r.height > 1500 && depth < 9 && c.children.length) visit(c, depth + 1);
      else if (named || r.height <= 1500 || !c.children.length) out.push({ y: r.top + scrollY, h: r.height });
    }
  };
  visit(document.body, 0);
  out.sort((a, b) => a.y - b.y);
  const clean = [];
  for (const s of out) {
    const last = clean[clean.length - 1];
    if (last && s.y < last.y + last.h * 0.7) continue;
    // The first screen is already the cover.
    if (s.y < 80 && s.h <= 1000) continue;
    clean.push(s);
  }
  return { sections: clean };
})();
