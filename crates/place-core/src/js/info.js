(() => {
  const m = n => document.querySelector(`meta[property="${n}"],meta[name="${n}"]`)?.content || '';
  return { title: m('og:title') || document.title, description: m('og:description') || m('description') };
})();
