/** Ferme une fenêtre modale d'un clic sur le fond. Le clic doit aussi commencer dehors : une sélection de texte
 *  relâchée hors de la fenêtre ne la ferme pas. */
export function dismissable(dialog: HTMLDialogElement, close: () => void) {
  let pressedOutside = false;
  const outside = (e: MouseEvent) => {
    if (e.target !== dialog) return false;
    const r = dialog.getBoundingClientRect();
    return e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
  };
  const down = (e: PointerEvent) => (pressedOutside = outside(e));
  const click = (e: MouseEvent) => {
    if (pressedOutside && outside(e)) close();
    pressedOutside = false;
  };
  dialog.addEventListener('pointerdown', down);
  dialog.addEventListener('click', click);
  return {
    update(next: () => void) {
      close = next;
    },
    destroy() {
      dialog.removeEventListener('pointerdown', down);
      dialog.removeEventListener('click', click);
    },
  };
}
