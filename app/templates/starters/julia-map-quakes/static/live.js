// Reloads the page when the app changes (GET __live), so every save shows at
// once. Its own file, so a mistake in the page's script cannot stop it. The
// path is relative, so it works at / and behind Cove's /port/<n>/.
(() => {
  let seen = null;
  setInterval(async () => {
    if (document.hidden) return;
    try {
      const { version } = await (await fetch('__live', { cache: 'no-store' })).json();
      if (seen !== null && version !== seen) location.reload();
      seen = version;
    } catch {
      // The server is restarting, or a login page answered: ask again next tick.
    }
  }, 700);
})();
