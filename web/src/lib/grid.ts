export interface Cell {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface GridItem {
  id: number;
  x: number | null;
  y: number | null;
  w: number;
  h: number;
  /** Pas des positions horizontales, 1 par défaut. */
  step?: number;
}

export interface Arrangement {
  cells: Map<number, Cell>;
  /** La disposition enregistrée ne tient pas dans `cols` colonnes : les tuiles suivent l'ordre de lecture. */
  reflowed: boolean;
}

const overlaps = (a: Cell, b: Cell) => a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;

export function firstFree(cells: Iterable<Cell>, cols: number, w: number, h: number, step = 1): Cell {
  const taken = [...cells];
  w = Math.min(w, cols);
  for (let y = 0; ; y++) {
    for (let x = 0; x + w <= cols; x += step) {
      const cell = { x, y, w, h };
      if (!taken.some((c) => overlaps(c, cell))) return cell;
    }
  }
}

/**
 * Cases affichées des tuiles d'une section. `pin` impose la case d'une tuile (glisser, redimensionnement) : les tuiles
 * qu'elle recouvre passent au-dessus d'elle s'il y a la place, sinon en dessous. Toutes remontent ensuite tant que la
 * case du dessus est libre ; avec `keepRows`, ce sont les rangées qui remontent, d'un bloc (voir `stack`).
 */
export function arrange(
  items: GridItem[],
  cols: number,
  pin?: { id: number; x: number; y: number },
  keepRows = false,
): Arrangement {
  const sized = items.map((item, index) => ({ ...item, w: Math.min(item.w, cols), index }));
  const isPlaced = (i: GridItem): i is GridItem & { x: number; y: number } => i.x !== null && i.y !== null;
  const reflowed = sized.some((i) => isPlaced(i) && i.x + i.w > cols);
  const reading = (a: (typeof sized)[number], b: (typeof sized)[number]) =>
    isPlaced(a) && isPlaced(b) ? a.y - b.y || a.x - b.x || a.index - b.index : isPlaced(a) ? -1 : isPlaced(b) ? 1 : a.index - b.index;

  const placed: (Cell & { id: number })[] = [];
  const free = (cell: Cell) => !placed.some((c) => overlaps(c, cell));
  let pinned: Cell | null = null;
  const pinItem = pin && sized.find((i) => i.id === pin.id);
  if (pin && pinItem) {
    const step = pinItem.step ?? 1;
    const x = Math.floor(Math.max(0, pin.x) / step) * step;
    pinned = { x: Math.min(x, cols - pinItem.w), y: Math.max(0, pin.y), w: pinItem.w, h: pinItem.h };
    placed.push({ id: pin.id, ...pinned });
  }
  const rest = sized.filter((i) => i.id !== pinItem?.id).sort(reading);
  for (const item of rest) {
    if (reflowed || !isPlaced(item)) continue;
    const cell = { x: item.x, y: item.y, w: item.w, h: item.h };
    if (pinned && overlaps(cell, pinned)) {
      const above = { ...cell, y: pinned.y - cell.h };
      if (above.y >= 0 && free(above)) cell.y = above.y;
    }
    while (!free(cell)) cell.y++;
    placed.push({ id: item.id, ...cell });
  }
  for (const item of rest) {
    if (!reflowed && isPlaced(item)) continue;
    placed.push({ id: item.id, ...firstFree(placed, cols, item.w, item.h, item.step) });
  }

  if (keepRows) return { cells: stack(placed), reflowed };
  const cells = new Map<number, Cell>();
  const done: Cell[] = [];
  const clear = (cell: Cell) => !done.some((c) => overlaps(c, cell));
  for (const p of placed.sort((a, b) => a.y - b.y || a.x - b.x)) {
    const cell = { x: p.x, y: p.y, w: p.w, h: p.h };
    while (!clear(cell)) cell.y++;
    while (cell.y > 0 && clear({ ...cell, y: cell.y - 1 })) cell.y--;
    done.push(cell);
    cells.set(p.id, cell);
  }
  return { cells, reflowed };
}

/**
 * Les tuiles d'une même rangée restent alignées, chacune dans sa colonne : une rangée remonte juste sous ce qui reste
 * au-dessus d'elle. Une tuile cachée à ce lecteur laisse un blanc au lieu d'aspirer celles du dessous dans sa case, et
 * une tuile moins haute que chez l'administrateur ne laisse pas de vide.
 */
function stack(placed: (Cell & { id: number })[]): Map<number, Cell> {
  const cells = new Map<number, Cell>();
  const done: Cell[] = [];
  const rows = [...new Set(placed.map((p) => p.y))].sort((a, b) => a - b);
  let floor = 0;
  for (const row of rows) {
    const members = placed.filter((p) => p.y === row);
    const under = (p: Cell) =>
      Math.max(0, ...done.filter((c) => c.x < p.x + p.w && p.x < c.x + c.w).map((c) => c.y + c.h));
    floor = Math.max(floor, ...members.map(under));
    for (const p of members) {
      const cell = { x: p.x, y: floor, w: p.w, h: p.h };
      done.push(cell);
      cells.set(p.id, cell);
    }
  }
  return cells;
}
