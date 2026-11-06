'use strict';
const overviewButton = document.querySelector('#overview-image');
const themeButtons = [document.querySelector('#light-view'), document.querySelector('#dark-view')];
themeButtons.forEach((button, index) => button.addEventListener('click', () => {
  const source = index ? 'assets/pulse-dark.png' : 'assets/pulse-overview.png';
  overviewButton.dataset.image = source;
  overviewButton.querySelector('img').src = source;
  themeButtons.forEach(candidate => candidate.setAttribute('aria-pressed', String(candidate === button)));
}));
document.querySelector('#price-button').addEventListener('click', event => {
  event.preventDefault();
  document.querySelector('#purchase-status').hidden = false;
});
const dialog = document.querySelector('#image-dialog');
document.querySelectorAll('[data-image]').forEach(button => button.addEventListener('click', () => {
  dialog.querySelector('img').src = button.dataset.image;
  dialog.querySelector('img').alt = button.querySelector('img').alt;
  dialog.showModal();
}));
dialog.querySelector('button').addEventListener('click', () => dialog.close());
dialog.addEventListener('click', event => {
  if (event.target !== dialog) return;
  const bounds = dialog.getBoundingClientRect();
  if (event.clientX < bounds.left || event.clientX > bounds.right || event.clientY < bounds.top || event.clientY > bounds.bottom) dialog.close();
});
document.querySelector('#year').textContent = new Date().getFullYear();
