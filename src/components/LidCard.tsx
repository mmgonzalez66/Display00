import { memo, useEffect, useState, useSyncExternalStore } from "react";
import { listen } from "@tauri-apps/api/event";
import { getSettings, saveSettings, setLidMode } from "../lib/api";
import { lidCache, settingsCache, sysInfoCache } from "../lib/backendCache";
import { pollWhileVisible } from "../lib/ipcCache";
import type { Settings } from "../lib/types";

/** «lid-changed» se escucha una sola vez para toda la app (no en cada montaje de la
 *  tarjeta) y avisa a las tarjetas montadas. */
const lidChanged = new Set<() => void>();
let lidEvents: Promise<unknown> | null = null;
function onLidChanged(cb: () => void) {
  lidChanged.add(cb);
  lidEvents ??= listen("lid-changed", () => lidChanged.forEach((f) => f())).catch((e: unknown) => {
    console.warn("Display00: no se pudo escuchar lid-changed; la tapa se verá con el sondeo (5 s)", e);
    lidEvents = null; // sin evento queda el sondeo; el próximo montaje lo reintenta
  });
  return () => void lidChanged.delete(cb);
}

/** Tarjeta del modo tapa: solo se muestra en la pantalla interna del portátil. El estado vive
 *  en lib/backendCache: el panel se remonta en cada selección y no debe repetir las lecturas
 *  ni volver a aparecer tarde. */
export const LidCard = memo(function LidCard() {
  const sys = useSyncExternalStore(sysInfoCache.subscribe, sysInfoCache.peek);
  const status = useSyncExternalStore(lidCache.subscribe, lidCache.peek) ?? null;
  const settings = useSyncExternalStore(settingsCache.subscribe, settingsCache.peek) ?? null;
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  // Sin nada guardado aún, estado y ajustes llegan juntos: si los ajustes llegaran después,
  // lo del bloqueo aparecería dentro de la tarjeta ya pintada y empujaría lo de debajo.
  const [ready, setReady] = useState(() => lidCache.peek() !== undefined && settingsCache.peek() !== undefined);
  const available = sys?.lidAvailable ?? true;

  useEffect(() => {
    // Que haya tapa no cambia durante la sesión: basta con la primera respuesta.
    if (sysInfoCache.peek() === undefined)
      sysInfoCache.get().catch((e: unknown) => console.warn("Display00: no se pudo leer la información del sistema", e));
  }, []);

  useEffect(() => {
    if (!available) return;
    const ok = () => setLoadError(null);
    const fail = (e: unknown) => setLoadError(String(e));
    const refresh = () => lidCache.get({ fresh: true }).then(ok, fail);
    Promise.all([
      lidCache.get().then(ok, fail),
      settingsCache.get().catch((e: unknown) => setError(String(e))),
    ]).then(() => setReady(true));
    // La tapa llega al instante por evento; el estado del servicio, cada pocos segundos y solo
    // con la ventana visible (al volver a verse, en el acto).
    const unEvents = onLidChanged(refresh);
    const stop = pollWhileVisible(refresh, 5000);
    return () => {
      stop();
      unEvents();
    };
  }, [available]);

  if (!available || !ready) return null;
  // Sin estado (Hyprland no responde...): mostrar el error en vez de ocultar la tarjeta.
  if (!status) {
    const msg = loadError ?? error;
    return msg ? (
      <section className="card">
        <div className="card-head">
          <h3>Tapa del portátil</h3>
        </div>
        <p className="warn">{msg}</p>
      </section>
    ) : null;
  }
  if (!status.lid) return null;

  const toggle = async (enabled: boolean) => {
    setBusy(true);
    setError(null);
    try {
      lidCache.set(await setLidMode(enabled));
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  const on = status.enabled;

  const updateSettings = async (patch: Partial<Settings>) => {
    if (!settings) return;
    const prev = settings;
    settingsCache.set({ ...settings, ...patch });
    setError(null);
    try {
      // Sobre los ajustes actuales del disco: no pisar p. ej. "actualizar automáticamente",
      // que se cambia en otro sitio mientras esta tarjeta sigue abierta.
      settingsCache.set(await saveSettings({ ...(await getSettings()), ...patch }));
    } catch (e) {
      // No se guardó: la tarjeta vuelve a mostrar lo que hay en disco.
      settingsCache.set(prev);
      setError(String(e));
    }
  };

  return (
    <section className="card">
      <div className="card-head">
        <h3>Tapa del portátil</h3>
        <span className={`chip ${status.lid === "closed" ? "chip-warn" : ""}`}>
          {status.lid === "closed" ? "Cerrada" : "Abierta"}
        </span>
      </div>

      <label className={`toggle ${busy ? "busy" : ""}`}>
        <span className="toggle-text">
          <strong>Apagar al cerrar la tapa</strong>
          <small>
            Con un monitor HDMI/DisplayPort conectado, ese pasa a ser el único. Si lo
            apagas con la tapa cerrada, el equipo sigue encendido y todo vuelve al
            encender un monitor o abrir la tapa.
          </small>
        </span>
        <input
          type="checkbox"
          checked={on}
          disabled={busy}
          onChange={(e) => toggle(e.target.checked)}
        />
        <span className="toggle-track" />
      </label>

      {on && settings && (
        <div className="sub">
          <label className="toggle">
            <span className="toggle-text">
              <strong>Bloquear la sesión</strong>
              <small>Al cerrar la tapa sin monitor externo, o si este se apaga con la tapa cerrada.</small>
            </span>
            <input
              type="checkbox"
              checked={settings.lockOnLidClose}
              onChange={(e) => updateSettings({ lockOnLidClose: e.target.checked })}
            />
            <span className="toggle-track" />
          </label>
          {settings.lockOnLidClose && (
            <label className="field">
              <span>Comando de bloqueo</span>
              <input
                // Se vuelve a montar al cambiar el valor guardado (también al revertirlo).
                key={settings.lockCommand}
                type="text"
                spellCheck={false}
                defaultValue={settings.lockCommand}
                onBlur={(e) => updateSettings({ lockCommand: e.target.value })}
              />
            </label>
          )}
        </div>
      )}

      {on && (
        <p className={`status ${status.active ? "ok" : "bad"}`}>
          {status.active ? "● Servicio activo" : "● Servicio detenido: revisa journalctl --user -u display00d"}
        </p>
      )}

      {status.conflict && (
        <p className="warn">
          Tu configuración de Hyprland ya tiene binds de tapa (<code>switch:Lid Switch</code>).
          Desactívalos para que no interfieran con Display00.
        </p>
      )}

      {/* Lo de arriba es la última lectura buena: si las siguientes fallan, que se vea. */}
      {loadError && <p className="warn">{loadError}</p>}
      {error && <p className="warn">{error}</p>}
    </section>
  );
});
