import { t } from './i18n';

const LOGO = 512;
const WALLPAPER = { width: 2560, height: 1600 };

async function read(file: File): Promise<HTMLImageElement> {
  const image = new Image();
  image.src = URL.createObjectURL(file);
  try {
    await image.decode();
    return image;
  } catch {
    throw new Error(t.imageUnreadable);
  } finally {
    // L'image décodée reste utilisable ; seule son adresse est libérée.
    URL.revokeObjectURL(image.src);
  }
}

function draw(width: number, height: number): [HTMLCanvasElement, CanvasRenderingContext2D] {
  const canvas = Object.assign(document.createElement('canvas'), { width, height });
  return [canvas, canvas.getContext('2d')!];
}

function encode(canvas: HTMLCanvasElement, type: string, quality?: number): Promise<Blob> {
  return new Promise((resolve, reject) =>
    canvas.toBlob((blob) => (blob ? resolve(blob) : reject(new Error(t.imageUnreadable))), type, quality),
  );
}

/** Logo centré dans un carré transparent de 512 pixels : la taille attendue pour l'icône d'une application installée. */
export async function toLogo(file: File): Promise<Blob> {
  const image = await read(file);
  // Un SVG sans dimensions n'en annonce aucune dans certains navigateurs.
  const width = image.naturalWidth || LOGO;
  const height = image.naturalHeight || LOGO;
  const scale = LOGO / Math.max(width, height);
  const [canvas, context] = draw(LOGO, LOGO);
  const [w, h] = [width * scale, height * scale];
  context.drawImage(image, (LOGO - w) / 2, (LOGO - h) / 2, w, h);
  return encode(canvas, 'image/png');
}

/** Image de fond ramenée à la taille d'un grand écran, jamais agrandie. */
export async function toWallpaper(file: File): Promise<Blob> {
  const image = await read(file);
  const { naturalWidth: width, naturalHeight: height } = image;
  if (!width || !height) throw new Error(t.imageUnreadable);
  const scale = Math.min(1, Math.max(WALLPAPER.width / width, WALLPAPER.height / height));
  const [canvas, context] = draw(Math.round(width * scale), Math.round(height * scale));
  context.drawImage(image, 0, 0, canvas.width, canvas.height);
  const webp = await encode(canvas, 'image/webp', 0.82);
  // Safari n'écrit pas le WebP et rend du PNG, bien plus lourd pour une photo.
  return webp.type === 'image/webp' ? webp : encode(canvas, 'image/jpeg', 0.82);
}
