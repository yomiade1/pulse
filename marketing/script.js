'use strict';
// Light/dark screenshot switch.
const overviewButton = document.querySelector('#overview-image');
const themeButtons = [document.querySelector('#light-view'), document.querySelector('#dark-view')];
themeButtons.forEach((button, index) => button.addEventListener('click', () => {
  const source = index ? 'assets/pulse-dark.png' : 'assets/pulse-overview.png';
  overviewButton.dataset.image = source;
  overviewButton.querySelector('img').src = source;
  themeButtons.forEach(candidate => candidate.setAttribute('aria-pressed', String(candidate === button)));
}));

// Purchasing is not open; say so instead of navigating anywhere.
document.querySelector('#price-button').addEventListener('click', event => {
  event.preventDefault();
  document.querySelector('#purchase-status').hidden = false;
});

// Screenshot lightbox.
const dialog = document.querySelector('#image-dialog');
document.querySelectorAll('[data-image]').forEach(button => button.addEventListener('click', () => {
  const image = dialog.querySelector('img');
  image.src = button.dataset.image;
  image.alt = button.querySelector('img').alt;
  dialog.showModal();
}));
dialog.querySelector('.close-dialog').addEventListener('click', () => dialog.close());
dialog.addEventListener('click', event => {
  if (event.target === dialog) dialog.close();
});

// Copy buttons on code blocks.
document.querySelectorAll('[data-copy]').forEach(button => button.addEventListener('click', async () => {
  const text = document.getElementById(button.dataset.copy).textContent;
  try {
    await navigator.clipboard.writeText(text);
    button.textContent = 'Copied';
  } catch {
    button.textContent = 'Select and copy';
  }
  setTimeout(() => { button.textContent = 'Copy'; }, 1800);
}));

document.querySelector('#year').textContent = new Date().getFullYear();
