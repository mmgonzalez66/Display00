import type { Monitor } from "./types";

/** Campos de un monitor que edita el usuario: los únicos que cuentan como cambio y los que
 *  se conservan al llegar el estado de Hyprland. Un campo editable nuevo se añade solo aquí. */
export const EDITABLE = [
  "width", "height", "refreshRate", "x", "y", "scale", "transform", "disabled", "vrr", "mirror",
] as const satisfies readonly (keyof Monitor)[];

type Editable = Pick<Monitor, (typeof EDITABLE)[number]>;

/** Huella de los campos editables (para saber si hay cambios). */
export const editable = (m: Monitor) => EDITABLE.map((k) => m[k]).join();

export const pickEditable = (m: Monitor): Editable =>
  Object.fromEntries(EDITABLE.map((k) => [k, m[k]])) as Editable;

/** Igualdad estructural de las listas de monitores (los campos son planos). */
export const sameMonitors = (a: Monitor[], b: Monitor[]) => JSON.stringify(a) === JSON.stringify(b);

/** Incorpora el estado real de Hyprland sin perder lo que el usuario está editando:
 *  los monitores modificados (y no aplicados) conservan los valores del usuario.
 *  Los que no cambian conservan su objeto (y la lista entera, si no cambia ninguno): así
 *  sus tarjetas memoizadas no se repintan (al mover el foco de pantalla solo cambian dos). */
export function mergeMonitors(current: Monitor[], original: Monitor[], next: Monitor[]): Monitor[] {
  const merged = next.map((n) => {
    const c = current.find((m) => m.name === n.name);
    const o = original.find((m) => m.name === n.name);
    const r = c && o && editable(c) !== editable(o) ? { ...n, ...pickEditable(c) } : n;
    return c && sameMonitors([c], [r]) ? c : r;
  });
  return merged.length === current.length && merged.every((m, i) => m === current[i]) ? current : merged;
}
