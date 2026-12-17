// Thème réellement affiché : choix du compte (`data-theme`) sinon celui de l'appareil.
const media = matchMedia('(prefers-color-scheme: dark)');

function current(): boolean {
  const chosen = document.documentElement.dataset.theme;
  return chosen === 'dark' || (chosen !== 'light' && media.matches);
}

let dark = $state(current());
media.addEventListener('change', () => (dark = current()));
new MutationObserver(() => (dark = current())).observe(document.documentElement, {
  attributes: true,
  attributeFilter: ['data-theme'],
});

export const theme = {
  get dark() {
    return dark;
  },
};
