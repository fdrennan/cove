// The site's browser code. Back to the top when an app's page opens, so a
// long home page does not leave the new page scrolled out of sight.
document.addEventListener("shiny:inputchanged", function (e) {
  if (/(^|-)(open|go)_/.test(e.name) || /(^|-)home$/.test(e.name)) {
    window.scrollTo(0, 0);
  }
});
