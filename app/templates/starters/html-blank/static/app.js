// The page's own script: plain JavaScript, run by the browser as written.
'use strict';
const button = document.getElementById('count');
let clicks = 0;
button.addEventListener('click', () => {
  clicks += 1;
  button.textContent = `Clicked ${clicks} time${clicks === 1 ? '' : 's'}`;
});
