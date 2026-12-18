// Au-delà d'une fenêtre de 1920 px, la page s'agrandit d'un bloc au lieu de seulement étirer les tuiles. Le zoom ne
// suit qu'une part de l'élargissement (1,2 sur un 1440p) : au-delà, tout paraissait trop gros. Jamais de réduction : le
// texte reste lisible sur un portable.
const REFERENCE_WIDTH = 1920;
const GROWTH = 0.6;
const MAX_ZOOM = 1.5;

export function followWindowWidth() {
  if (!CSS.supports('zoom', '1.5')) return;
  const root = document.documentElement;
  const apply = () => {
    const wider = Math.max(0, window.innerWidth / REFERENCE_WIDTH - 1);
    const zoom = Math.min(MAX_ZOOM, 1 + wider * GROWTH);
    root.style.zoom = zoom === 1 ? '' : String(zoom);
    // Le zoom agrandit aussi vw et vh : les tailles calées sur la fenêtre les divisent par --zoom.
    root.style.setProperty('--zoom', String(zoom));
  };
  apply();
  window.addEventListener('resize', apply);
}
