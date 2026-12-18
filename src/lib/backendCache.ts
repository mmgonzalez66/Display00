/** Lecturas del backend que comparten LidCard y Ajustes (ver ipcCache.ts). */
import { useCallback, useEffect, useState, useSyncExternalStore } from "react";
import { getSettings, knownMonitors, lidStatus, systemInfo } from "./api";
import { cached, type Cached } from "./ipcCache";

/** Cambia poco: como mucho, el estado del servicio que enseña Ajustes › Acerca de. */
export const sysInfoCache = cached(systemInfo, 10_000);
/** Quien guarda vuelve a leer del disco antes (no pisar otros cambios) y deja aquí el resultado. */
export const settingsCache = cached(getSettings, 10_000);
/** Estado de la tapa y del servicio: LidCard lo sondea cada 5 s con la ventana visible. */
export const lidCache = cached(lidStatus, 5_000);
/** Cambia al conectar monitores: se vuelve a pedir al abrir el apartado, enseñando mientras lo último. */
export const knownCache = cached(knownMonitors, 3_000);

/** El último valor de `c` al instante (`undefined` si aún no hay ninguno) y, si está
 *  viejo, lo pide al montar o al pasar `enabled` a true. `error` es el de la última lectura
 *  hecha desde aquí; `reload` vuelve a leer (p. ej. tras borrar algo) y lo actualiza. */
export function useCached<T>(
  c: Cached<T>,
  enabled = true,
): { value: T | undefined; error: string | null; reload: () => Promise<void> } {
  const value = useSyncExternalStore(c.subscribe, c.peek);
  const [error, setError] = useState<string | null>(null);
  const fetch = useCallback(
    (fresh: boolean) =>
      c.get({ fresh }).then(
        () => setError(null),
        (e: unknown) => setError(String(e)),
      ),
    [c],
  );
  useEffect(() => {
    if (enabled) void fetch(false);
  }, [fetch, enabled]);
  const reload = useCallback(() => fetch(true), [fetch]);
  return { value, error, reload };
}
