// Tells Cove which file draws what you click, so Cove's Files and Editor
// follow the App: the file opens, at its line, and Files goes to its folder.
// Mark any element with data-cove-source="src/r/apps/scatter.R" (and
// data-cove-line="12" for a line); a page of the site also gets
// data-cove-page, so opening it names its file. Outside Cove it does nothing.
(() => {
  if (window.parent === window) return;
  let last = "";
  let page = null;
  const say = (el) => {
    const path = el && el.getAttribute("data-cove-source");
    if (!path) return;
    const line = parseInt(el.getAttribute("data-cove-line") || "", 10) || undefined;
    const key = path + ":" + (line || "");
    if (key === last) return;
    last = key;
    window.parent.postMessage({ cove: "source", path: path, line: line }, "*");
  };
  // The page on screen: the visible element marked data-cove-page.
  const shown = () => {
    const now = Array.from(document.querySelectorAll("[data-cove-page]")).find((e) => e.offsetParent !== null);
    if (now && now !== page) {
      page = now;
      say(now);
    }
  };
  // A click names the file behind it. A page coming on screen - opened by a
  // click, by the server, or by Back - names its own once it is drawn.
  document.addEventListener("click", (e) => {
    say(e.target.closest && e.target.closest("[data-cove-source]"));
  }, true);
  let pending = 0;
  const soon = () => {
    clearTimeout(pending);
    pending = setTimeout(shown, 120);
  };
  new MutationObserver(soon).observe(document.documentElement, { subtree: true, childList: true, attributes: true, attributeFilter: ["class", "style", "hidden"] });
  window.addEventListener("popstate", soon);
  window.addEventListener("load", soon);
})();
