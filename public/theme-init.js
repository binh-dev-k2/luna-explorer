(function () {
  var mode = 'dark';
  try {
    if (localStorage.getItem('luna.theme') === 'light') mode = 'light';
  } catch (_e) {}
  var root = document.documentElement;
  root.dataset.theme = mode;
  root.style.backgroundColor = mode === 'light' ? '#ffffff' : '#0a0a0a';
  var meta = document.querySelector('meta[name="color-scheme"]');
  if (meta) meta.setAttribute('content', mode);
})();
