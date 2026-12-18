import { invoke } from "@tauri-apps/api/core";
import type { ApplyStarted, ConfigPreview, Conflict, KnownMonitor, LidStatus, Monitor, Settings, SystemInfo, TakeoverReport, UpdateStatus } from "./types";

export const getMonitors = () => invoke<Monitor[]>("get_monitors");

export const previewConfig = (monitors: Monitor[]) =>
  invoke<ConfigPreview>("preview_config", { monitors });

export const lidStatus = () => invoke<LidStatus>("lid_status");

export const setLidMode = (enabled: boolean) =>
  invoke<LidStatus>("set_lid_mode", { enabled });

export const getSettings = () => invoke<Settings>("get_settings");

export const saveSettings = (settings: Settings) =>
  invoke<Settings>("save_settings", { settings });

export const applyMonitors = (monitors: Monitor[]) =>
  invoke<ApplyStarted>("apply_monitors", { monitors });

export const confirmApply = () => invoke<string>("confirm_apply");

export const revertApply = () => invoke<void>("revert_apply");

export const setAutoConfigure = (enabled: boolean) =>
  invoke<Settings>("set_auto_configure", { enabled });

export const knownMonitors = () => invoke<KnownMonitor[]>("known_monitors");

export const forgetMonitor = (id: string) => invoke<void>("forget_monitor", { id });

/** Información del sistema. Falla con el error del backend: la caché compartida
 *  (backendCache) conserva entonces lo último que se leyó bien. */
export const systemInfo = () => invoke<SystemInfo>("system_info");

export const addInclude = () => invoke<void>("add_include");

export const scanConflicts = () => invoke<Conflict[]>("scan_conflicts");

export const takeover = () => invoke<TakeoverReport>("takeover");

export const restorePreviousConfig = () => invoke<number>("restore_previous_config");

export const autoPlan = () => invoke<Monitor[]>("auto_plan");

export const completeOnboarding = () => invoke<void>("complete_onboarding");

/** Estado de actualizaciones sin red; null si el backend no lo ofrece. */
export const updateStatus = (): Promise<UpdateStatus | null> =>
  invoke<UpdateStatus>("update_status").catch(() => null);

export const checkUpdates = () => invoke<UpdateStatus>("check_updates");

/** `true` si se instaló una versión nueva, `false` si ya estaba al día. */
export const installUpdate = () => invoke<boolean>("install_update");

/** Cierra la app y abre la versión recién instalada. */
export const relaunchApp = () => invoke<void>("relaunch_app");
export const openRepo = () => invoke<void>("open_repo");
