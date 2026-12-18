export type SettingsSectionId = "apariencia" | "pantallas" | "actualizaciones" | "acerca";
export interface SettingsSection { id: SettingsSectionId; label: string; description: string }

export const SETTINGS_SECTIONS: readonly SettingsSection[] = [
  { id: "apariencia", label: "Apariencia", description: "Tema y aspecto de la aplicación" },
  { id: "pantallas", label: "Pantallas", description: "Autoconfiguración y monitores recordados" },
  { id: "actualizaciones", label: "Actualizaciones", description: "Versión y actualizaciones automáticas" },
  { id: "acerca", label: "Acerca de", description: "Versión, sistema y novedades" },
];

export const DEFAULT_SECTION: SettingsSectionId = "apariencia";
export const SECTION_STORAGE_KEY = "display00.settingsSection";

const ALIASES: Record<string, SettingsSectionId> = {
  automatizacion: "pantallas",
  monitores: "pantallas",
  sistema: "acerca",
};

/** Convierte cualquier valor en un id de sección válido (alias heredados incluidos). */
export function normalizeSection(v: unknown): SettingsSectionId {
  if (typeof v !== "string") return DEFAULT_SECTION;
  const s = v.trim().toLowerCase();
  const hit = SETTINGS_SECTIONS.find((x) => x.id === s);
  return hit ? hit.id : (ALIASES[s] ?? DEFAULT_SECTION);
}

/** Sección siguiente/anterior, con vuelta en los extremos. */
export function stepSection(current: SettingsSectionId, dir: 1 | -1): SettingsSectionId {
  const n = SETTINGS_SECTIONS.length;
  const i = SETTINGS_SECTIONS.findIndex((x) => x.id === normalizeSection(current));
  return SETTINGS_SECTIONS[(i + dir + n) % n].id;
}

/**
 * Estado del servicio para Ajustes. `running` es `undefined` con una versión del backend
 * que no lo informa. Sin él, la autoconfiguración y el modo tapa no hacen nada.
 */
export function daemonState(running: boolean | undefined, error?: string | null): string {
  if (running === undefined) return "";
  if (running) return "en marcha";
  return error ? `parado: ${error}` : "parado";
}
