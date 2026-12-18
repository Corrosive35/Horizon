// Au-delà d'une fenêtre de 1920 px, la page s'agrandit d'un bloc au lieu d'étirer les tuiles : un écran 1440p montre
// le même tableau qu'un 1080p, en plus grand. Jamais de réduction : le texte reste lisible sur un portable.
const REFERENCE_WIDTH = 1920;
const MAX_ZOOM = 1.5;

export function followWindowWidth() {
  if (!CSS.supports('zoom', '1.5')) return;
  const root = document.documentElement;
  const apply = () => {
    const zoom = Math.min(MAX_ZOOM, Math.max(1, window.innerWidth / REFERENCE_WIDTH));
    root.style.zoom = zoom === 1 ? '' : String(zoom);
    // Le zoom agrandit aussi vw et vh : les tailles calées sur la fenêtre les divisent par --zoom.
    root.style.setProperty('--zoom', String(zoom));
  };
  apply();
  window.addEventListener('resize', apply);
}
