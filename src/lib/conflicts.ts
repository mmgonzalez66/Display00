import type { Conflict, TakeoverResult } from "./types";

export interface ConflictGroup {
  file: string;
  items: Conflict[];
}

/** Agrupa los conflictos por archivo (orden de aparición) y ordena por línea. */
export function groupConflicts(list: Conflict[]): ConflictGroup[] {
  const map = new Map<string, Conflict[]>();
  for (const c of list) map.set(c.file, [...(map.get(c.file) ?? []), c]);
  return [...map].map(([file, items]) => ({
    file,
    items: [...items].sort((a, b) => a.startLine - b.startLine),
  }));
}

/** "12" o "12–15". */
export const lineRange = (c: Conflict) =>
  c.endLine > c.startLine ? `${c.startLine}–${c.endLine}` : `${c.startLine}`;

const plural = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;

export function takeoverSummary(r: TakeoverResult): string {
  const rules = plural(r.disabled, "regla desactivada", "reglas desactivadas");
  const files = plural(r.files.length, "archivo", "archivos");
  const bk = r.backups.length > 0 ? " Copia de seguridad creada." : "";
  const warn = r.warning ? ` ${r.warning}` : "";
  return `${rules} en ${files}.${bk}${warn}`;
}

export const restoreSummary = (n: number) =>
  `${plural(n, "línea restaurada", "líneas restauradas")}`;

export const isNoHyprland = (msg: string) => /Hyprland no está en ejecución/i.test(msg);
