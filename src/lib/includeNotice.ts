import type { IncludeInfo } from "./types.ts";

/** Dónde se recuerda el descarte del aviso de include (localStorage). */
export const INCLUDE_DISMISSED_KEY = "display00.includeDismissed";

/** El descarte vale para este par de archivos: si cambia cualquiera, se vuelve a avisar. */
export const includeKey = (inc: Pick<IncludeInfo, "main" | "file">) => `${inc.main}\n${inc.file}`;

/**
 * ¿Hay que avisar de que Hyprland no carga el archivo de monitores? No, si ya lo carga o si el
 * usuario descartó el aviso para estos archivos en una configuración de solo lectura (Nix,
 * Home Manager), donde volvería en cada arranque sin que pueda hacer nada desde la app. Si se
 * puede escribir, el descarte solo vale para la sesión (lo lleva la app, no se guarda): que
 * los cambios no se conserven al reiniciar no debe quedar oculto para siempre.
 */
export function showIncludeNotice(
  inc: Pick<IncludeInfo, "main" | "file" | "included" | "writable">,
  dismissed: string | null,
): boolean {
  return !inc.included && !(dismissed === includeKey(inc) && !inc.writable);
}
