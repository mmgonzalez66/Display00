export interface Monitor {
  id: number;
  name: string;
  description: string;
  make: string;
  model: string;
  serial: string;
  width: number;
  height: number;
  refreshRate: number;
  x: number;
  y: number;
  scale: number;
  transform: number;
  focused: boolean;
  disabled: boolean;
  dpmsStatus: boolean;
  vrr: boolean;
  availableModes: string[];
  /** Pantalla que duplica (conector), o null si extiende el escritorio. El backend envía
   *  también `mirrorOf` (el valor crudo de Hyprland, ya traducido aquí): no se usa. */
  mirror: string | null;
}

export interface LidStatus {
  internal: string | null;
  lid: "open" | "closed" | null;
  enabled: boolean;
  active: boolean;
  conflict: boolean;
}

export function isInternal(m: Monitor) {
  return /^(eDP|LVDS|DSI)/.test(m.name);
}

export interface ConfigPreview {
  lua: string;
  conf: string;
}

/** Tamaño lógico (en píxeles de layout) teniendo en cuenta escala y rotación. */
export function logicalSize(m: Monitor): { w: number; h: number } {
  const rotated = m.transform % 2 === 1;
  const w = Math.round((rotated ? m.height : m.width) / m.scale);
  const h = Math.round((rotated ? m.width : m.height) / m.scale);
  return { w, h };
}

export interface Settings {
  lidMode: boolean;
  autoConfigure: boolean;
  lockOnLidClose: boolean;
  lockCommand: string;
  autoUpdate: boolean;
}

export type UpdateKind = "deb" | "rpm" | "appImage" | "local" | "pacman" | "nix" | "nixSelf" | "dev";

export interface UpdateStatus {
  current: string;
  latest: string | null;
  available: boolean;
  kind: UpdateKind;
  automatic: boolean;
  instructions: string | null;
  /** Segundos Unix de la última comprobación. */
  lastCheck: number | null;
  error: string | null;
}

export interface KnownMonitor {
  id: string;
  conf: {
    width: number;
    height: number;
    refresh: number;
    scale: number;
    transform: number;
    vrr: boolean;
  };
  position: { x: number; y: number } | null;
  connected: boolean;
  profiles: number;
}

export interface IncludeInfo {
  flavor: "lua" | "classic";
  file: string;
  main: string;
  included: boolean;
  writable: boolean;
  line: string;
}

export interface SystemInfo {
  flavor: "lua" | "classic";
  hyprlandVersion: string;
  include: IncludeInfo;
  lidAvailable: boolean;
  /** managed: unidad de systemd de un paquete o NixOS; systemd: unidad de Display00; autostart: sin systemd. */
  serviceMode: "managed" | "systemd" | "autostart";
  lockCommand: string;
  hyprlandRunning: boolean;
  /** No existe todavía el archivo de ajustes ni la memoria de monitores. */
  firstRun: boolean;
  /** El daemon está en marcha. */
  daemonRunning?: boolean;
  /** Por qué no se pudo arrancar el daemon al abrir la app. */
  daemonError?: string | null;
  /** Sin systemd: el archivo de monitores arranca de verdad el servicio con Hyprland. */
  hyprlandAutostart?: boolean;
  /** `settings.json` existe pero no se puede leer: se usan los valores por defecto. */
  settingsError?: string | null;
}

export type ConflictKind = "monitorRule" | "monitorV2Block" | "luaMonitor" | "sourceMonitors";

export interface Conflict {
  file: string;
  startLine: number;
  endLine: number;
  text: string;
  kind: ConflictKind;
}

export interface TakeoverReport {
  disabled: number;
  files: string[];
  backups: string[];
  includeAdded: boolean;
  monitorsFile: string;
  /** Si la autoconfiguración quedó activada (puede fallar al final, con el control ya tomado). */
  autoConfigure: boolean;
  /** Lo que no se pudo completar después de tomar el control. */
  warning: string | null;
}

/** Respuesta de `apply_monitors`: segundos hasta que el cambio se revierte solo. */
export interface ApplyStarted {
  revertIn: number;
}
