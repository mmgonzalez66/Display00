/** Lógica pura de disposición y escalas (sin dependencias de React). */

export interface Placeable {
  id: number;
  name: string;
  x: number;
  y: number;
  w: number; // tamaño lógico
  h: number;
  disabled: boolean;
  mirror: string | null;
}

const PREFERRED_SCALES = [0.5, 0.75, 1, 1.2, 1.25, 1.5, 1.6, 1.75, 2, 2.25, 2.5, 3, 4];
const TOL = 0.005;

const nearInt = (v: number) => Math.abs(v - Math.round(v)) < TOL * Math.max(1, v / 1000);

/** Hyprland exige que ancho/escala y alto/escala sean (casi) enteros; si no, elige otra escala. */
export function isValidScale(width: number, height: number, scale: number) {
  return scale > 0 && nearInt(width / scale) && nearInt(height / scale);
}

/** Escalas ofrecidas para un modo: solo las válidas (más la actual si no lo es). */
export function validScales(width: number, height: number, current: number): number[] {
  const list = PREFERRED_SCALES.filter((s) => isValidScale(width, height, s));
  if (!list.includes(current)) list.push(current);
  return list.sort((a, b) => a - b);
}

/** Escala válida más cercana a `scale` (para cuando cambia la resolución). */
export function nearestValidScale(width: number, height: number, scale: number) {
  if (isValidScale(width, height, scale)) return scale;
  const list = PREFERRED_SCALES.filter((s) => isValidScale(width, height, s));
  if (list.length === 0) return 1;
  return list.reduce((a, b) => (Math.abs(b - scale) < Math.abs(a - scale) ? b : a));
}

/** Coloca las pantallas activas una junto a otra, alineadas arriba y sin huecos,
 *  respetando el orden horizontal actual. Los espejos y desactivadas no se tocan. */
export function arrange(items: Placeable[]): Map<number, { x: number; y: number }> {
  const out = new Map<number, { x: number; y: number }>();
  const active = items
    .filter((m) => !m.disabled && !m.mirror)
    .sort((a, b) => a.x - b.x || a.y - b.y || a.id - b.id);
  let x = 0;
  for (const m of active) {
    out.set(m.id, { x, y: 0 });
    x += m.w;
  }
  return out;
}

/** Entero seguro a partir de texto de un campo numérico; null si no es válido. */
export function parseCoord(s: string): number | null {
  if (!/^-?\d+$/.test(s.trim())) return null;
  const n = Number(s);
  return Number.isSafeInteger(n) && Math.abs(n) <= 100000 ? n : null;
}

/** ¿Tiene ya un modo? Hyprland lista un instante en 0x0 la pantalla recién conectada. */
export function hasMode(m: { width: number; height: number }): boolean {
  return m.width > 0 && m.height > 0;
}

export interface Mode {
  width: number;
  height: number;
  refreshRate: number;
}

/** Modos anunciados por Hyprland ("1920x1080@60.00Hz"); lo que no se entiende se ignora. */
export function parseModes(list: string[]): Mode[] {
  return list.flatMap((s) => {
    const m = s.match(/^(\d+)x(\d+)@([\d.]+)Hz$/);
    return m ? [{ width: +m[1], height: +m[2], refreshRate: +m[3] }] : [];
  });
}

/** Lo que cambia al volver a usar una pantalla. Desactivada desde el arranque de Hyprland no
 *  tiene modo (0x0) y no se podría aplicar: toma el mejor de los que anuncia (la mayor
 *  resolución y, en ella, la mayor frecuencia), como el servicio con una pantalla nueva. */
export function enablePatch(m: { width: number; height: number; scale: number; availableModes: string[] }) {
  const best = hasMode(m)
    ? undefined
    : parseModes(m.availableModes).sort((a, b) => b.width * b.height - a.width * a.height || b.refreshRate - a.refreshRate)[0];
  if (!best) return { disabled: false };
  return { disabled: false, ...best, scale: nearestValidScale(best.width, best.height, m.scale > 0 ? m.scale : 1) };
}

/** Motivo por el que una disposición no debe aplicarse (null si es válida): sin ninguna
 *  pantalla activa, con una activa sin modo o con duplicados a sí misma, a una desactivada o
 *  en cadena/círculo dejaría Hyprland sin imagen. Da el mismo veredicto que validate_layout
 *  (src-tauri/src/lib.rs), comprobado con la tabla compartida layout-cases.json; los textos
 *  son los de la interfaz y no siempre coinciden con los del backend. */
export function layoutProblem(
  ms: { name: string; disabled: boolean; mirror: string | null; width?: number; height?: number; scale?: number }[],
): string | null {
  if (ms.length === 0) return "No hay pantallas que aplicar";
  if (ms.every((m) => m.disabled)) return "Debe quedar al menos una pantalla activa";
  for (const m of ms) {
    if (m.disabled) continue;
    const badMode = m.width !== undefined && m.height !== undefined && !hasMode({ width: m.width, height: m.height });
    if (badMode || (m.scale !== undefined && !(Number.isFinite(m.scale) && m.scale > 0))) {
      return `Modo o escala no válidos en ${m.name}`;
    }
    if (!m.mirror) continue;
    const src = ms.find((o) => o.name === m.mirror);
    if (m.mirror === m.name || !src || src.disabled || src.mirror) {
      return `${m.name} no puede duplicar ${m.mirror}: elige otra pantalla activa que no sea un duplicado`;
    }
  }
  return null;
}

/** Nombres que se repiten (dos monitores iguales sin n.º de serie, un portátil de doble
 *  pantalla): esas pestañas añaden el conector para distinguirse. */
export function duplicateLabels(labels: string[]): Set<string> {
  const seen = new Set<string>();
  const twice = new Set<string>();
  for (const l of labels) (seen.has(l) ? twice : seen).add(l);
  return twice;
}
