import type { UpdateKind, UpdateStatus } from "./types";

export const KIND_LABEL: Record<UpdateKind, string> = {
  deb: "Paquete .deb",
  rpm: "Paquete .rpm",
  appImage: "AppImage",
  local: "Instalación local",
  pacman: "Paquete de pacman",
  nix: "Nix",
  nixSelf: "Nix",
  dev: "Compilado desde el código",
};

export const kindLabel = (k: UpdateKind) => KIND_LABEL[k] ?? k;

/**
 * Display00 no puede instalar las actualizaciones por sí mismo (no se puede alternar ni
 * instalar desde aquí). Lo decide el backend: depende también de la arquitectura y la libc.
 */
export const isManual = (s: UpdateStatus) => !s.automatic;

/** "hace 2 h" a partir de segundos Unix. */
export function relativeTime(ts: number | null, nowMs: number = Date.now()): string {
  if (ts == null) return "nunca";
  const s = Math.max(0, Math.floor(nowMs / 1000 - ts));
  if (s < 60) return "hace un momento";
  const m = Math.floor(s / 60);
  if (m < 60) return `hace ${m} min`;
  const h = Math.floor(m / 60);
  if (h < 24) return `hace ${h} h`;
  const d = Math.floor(h / 24);
  return d === 1 ? "hace 1 día" : `hace ${d} días`;
}

/** Explicación bajo el interruptor de actualización automática. */
export function autoExplanation(kind: UpdateKind, automatic = true): string {
  if (!automatic && kind !== "nix" && kind !== "dev") {
    return "En este sistema Display00 no puede actualizarse solo.";
  }
  switch (kind) {
    case "deb":
    case "rpm":
    case "pacman":
      return "El sistema instala las nuevas versiones cada pocas horas.";
    case "nix":
      return "Las actualizaciones se gestionan desde Nix (nixos-rebuild).";
    case "dev":
      return "Es una compilación de desarrollo: no se actualiza sola.";
    default:
      return "Display00 se actualiza solo en segundo plano.";
  }
}

/** ¿Hay que avisar al usuario en la barra superior? */
export function showUpdatePill(s: UpdateStatus | null, autoUpdate: boolean): boolean {
  return !!s && s.available && !!s.latest && (!s.automatic || !autoUpdate);
}
