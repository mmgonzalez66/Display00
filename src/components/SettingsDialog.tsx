import { Fragment, useEffect, useRef, useState } from "react";
import type { KeyboardEvent } from "react";
import { checkUpdates, forgetMonitor, getSettings, installUpdate, openRepo, saveSettings } from "../lib/api";
import { knownCache, settingsCache, sysInfoCache, useCached } from "../lib/backendCache";
import { autoExplanation, isManual, kindLabel, relativeTime } from "../lib/updates";
import { version } from "../../package.json";
import type { KnownMonitor, UpdateStatus } from "../lib/types";
import "./dialogs.css";
import { IconMonitor } from "./icons";
import { ThemeGallery } from "./ThemePicker";
import { WhatsNew } from "./WhatsNew";
import type { ChangelogEntry } from "../lib/changelog";
import { useDialog } from "../lib/useDialog";
import { useSlidingIndicator } from "../lib/useSlidingIndicator";
import { useTheme } from "../lib/theme";
import { UI_STYLES, useUiStyle } from "../lib/uiStyle";
import { onRadioKey } from "../lib/keys";
import {
  SECTION_STORAGE_KEY,
  SETTINGS_SECTIONS,
  daemonState,
  normalizeSection,
  stepSection,
  type SettingsSectionId,
} from "../lib/settingsSections";

interface Props {
  onClose: () => void;
  /** Estado de la autoconfiguración (null = aún desconocido) y acciones que abre App. */
  autoOn: boolean | null;
  onRequestAuto: (enable: boolean) => void;
  onRestore: () => void;
  update: UpdateStatus | null;
  onUpdate: (s: UpdateStatus) => void;
  autoUpdate: boolean;
  onAutoUpdate: (v: boolean) => void;
  /** La nueva versión ya está instalada: App reinicia la aplicación. */
  onInstalled: () => void;
  onToast: (msg: string, kind?: "ok" | "error") => void;
  /** Carga el historial de cambios; solo se llama al pulsar «Novedades». */
  loadChangelog: () => Promise<ChangelogEntry[]>;
  /** Apartado que se muestra al abrir. */
  initialSection?: SettingsSectionId;
}

const IconClose = () => (
  <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round">
    <path d="M18 6 6 18M6 6l12 12" />
  </svg>
);

/** "AOC 25G3ZM WKRQ9HA002046" → nombre "AOC 25G3ZM" y nº de serie aparte (heurística:
 *  el último bloque es la serie si es largo y alfanumérico). */
function splitId(id: string): { name: string; serial: string | null } {
  const base = id.replace(/ @\S+$/, "");
  const parts = base.split(" ");
  const last = parts[parts.length - 1];
  if (parts.length >= 3 && /^[A-Z0-9]{6,}$/i.test(last) && /\d/.test(last)) {
    return { name: parts.slice(0, -1).join(" "), serial: last };
  }
  return { name: base, serial: null };
}

function MemoryItem({ k, onForget }: { k: KnownMonitor; onForget: () => void }) {
  const [armed, setArmed] = useState(false);
  const timer = useRef<number | undefined>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);

  const click = () => {
    if (armed) {
      onForget();
      return;
    }
    setArmed(true);
    timer.current = window.setTimeout(() => setArmed(false), 3000);
  };

  const { name, serial } = splitId(k.id);
  const c = k.conf;

  return (
    <li className={`mem-item ${k.connected ? "" : "offline"}`}>
      <span className="mem-icon">
        <IconMonitor />
      </span>
      <div className="mem-main">
        <div className="mem-title">
          <strong title={k.id}>{name}</strong>
          {serial && <span className="mem-serial">S/N {serial}</span>}
          <span className={`mem-state ${k.connected ? "on" : ""}`}>
            {k.connected ? "Conectado" : "Desconectado"}
          </span>
        </div>
        <div className="mem-chips">
          <span className="mem-chip">
            {c.width}×{c.height}
          </span>
          <span className="mem-chip">{Math.round(c.refresh)} Hz</span>
          {c.scale !== 1 && <span className="mem-chip">{`Escala ${Math.round(c.scale * 100)}\u00a0%`}</span>}
          {c.vrr && <span className="mem-chip">VRR</span>}
          {k.position && (
            <span className="mem-chip">
              X {k.position.x} · Y {k.position.y}
            </span>
          )}
          <span className="mem-chip">
            {k.profiles} {k.profiles === 1 ? "disposición" : "disposiciones"}
          </span>
        </div>
      </div>
      <button
        className={`mem-forget ${armed ? "armed" : ""}`}
        onClick={click}
        aria-label={`${armed ? "¿Seguro? Olvidar" : "Olvidar"} ${name}`}
        title="La próxima vez que se conecte se tratará como un monitor nuevo"
      >
        {armed ? "¿Seguro?" : "Olvidar"}
      </button>
    </li>
  );
}

function UpdatesSection({ update, onUpdate, autoUpdate, onAutoUpdate, onInstalled, onToast }: Omit<Props, "onClose" | "autoOn" | "onRequestAuto" | "onRestore" | "loadChangelog" | "initialSection">) {
  const [checking, setChecking] = useState(false);
  const [installing, setInstalling] = useState(false);
  const [err, setErr] = useState<string | null>(null);

  if (!update) return <div className="mem-empty"><span className="spinner" aria-hidden="true" />Cargando…</div>;
  const manual = isManual(update);
  const pkgKind = update.kind === "deb" || update.kind === "rpm";

  const check = async () => {
    setChecking(true);
    setErr(null);
    try {
      onUpdate(await checkUpdates());
    } catch (e) {
      setErr(String(e));
    } finally {
      setChecking(false);
    }
  };

  const install = async () => {
    setInstalling(true);
    setErr(null);
    try {
      const installed = await installUpdate();
      if (!installed) {
        onToast("Ya tienes la última versión");
        onUpdate({ ...update, available: false });
        return;
      }
      const v = update.latest?.replace(/^v/, "") ?? "";
      onUpdate({ ...update, available: false, current: v || update.current });
      onInstalled();
    } catch (e) {
      setErr(String(e));
    } finally {
      setInstalling(false);
    }
  };

  const toggleAuto = async (v: boolean) => {
    onAutoUpdate(v);
    try {
      const s = await getSettings();
      settingsCache.set(await saveSettings({ ...s, autoUpdate: v }));
    } catch (e) {
      onAutoUpdate(!v);
      setErr(String(e));
    }
  };

  return (
    <section className="dlg-section">
      {update.available && (
        <div className="dlg-section-head">
          <span className="dlg-count">Nueva versión disponible</span>
        </div>
      )}
      <div className="dlg-card">
        <dl className="about-list">
          <dt>Versión actual</dt>
          <dd>v{update.current.replace(/^v/, "")}</dd>
          <dt>Instalación</dt>
          <dd>{kindLabel(update.kind)}</dd>
          <dt>Última versión</dt>
          <dd>
            {update.latest ? `v${update.latest.replace(/^v/, "")}` : "desconocida"}
            {" · "}
            comprobado {relativeTime(update.lastCheck)}
          </dd>
        </dl>
        <label className={`toggle ${manual ? "disabled" : ""}`}>
          <span className="toggle-text">
            <strong>Actualizar automáticamente</strong>
            <small>{autoExplanation(update.kind, update.automatic)}</small>
          </span>
          <input
            type="checkbox"
            checked={manual ? false : autoUpdate}
            disabled={manual}
            onChange={(e) => toggleAuto(e.target.checked)}
          />
          <span className="toggle-track" />
        </label>
        {manual && update.instructions && <pre className="upd-instructions">{update.instructions}</pre>}
        <div className="upd-actions">
          <button onClick={check} disabled={checking || installing} aria-busy={checking}>
            {checking && <span className="spinner" aria-hidden="true" />}
            {checking ? "Buscando…" : "Buscar actualizaciones"}
          </button>
          {update.available && !manual && (
            <button className="primary" onClick={install} disabled={installing || checking} aria-busy={installing}>
              {installing && <span className="spinner" aria-hidden="true" />}
              {installing ? "Instalando…" : "Instalar ahora"}
            </button>
          )}
        </div>
        {update.available && !manual && pkgKind && (
          <small className="upd-note">El sistema te pedirá la contraseña de administrador para instalar.</small>
        )}
        {(err || update.error) && (
          <p className="dlg-error" role="alert">
            {err ?? update.error}
          </p>
        )}
      </div>
    </section>
  );
}

export function SettingsDialog({ onClose, autoOn, onRequestAuto, onRestore, loadChangelog, initialSection, ...upd }: Props) {
  const [theme, setTheme] = useTheme();
  const [uiStyle, setUiStyle] = useUiStyle();
  const [error, setError] = useState<string | null>(null);
  const [changelog, setChangelog] = useState<ChangelogEntry[] | null>(null);

  const ref = useDialog<HTMLDivElement>(onClose);

  const [section, setSection] = useState<SettingsSectionId>(() => {
    let saved: string | null = null;
    try {
      saved = localStorage.getItem(SECTION_STORAGE_KEY);
    } catch {
      /* sin almacenamiento */
    }
    return normalizeSection(initialSection ?? saved);
  });
  // Cada apartado pide lo suyo al abrirse (Apariencia, nada): abrir Ajustes no espera al
  // backend. Lo último conocido se enseña al instante; `undefined` es «cargando», no «vacío».
  const { value: known, error: knownError, reload: reloadKnown } = useCached(knownCache, section === "pantallas");
  const { value: sys } = useCached(sysInfoCache, section === "acerca");
  // Entrada del apartado: escalonada al abrir; al cambiar, un fundido corto; y si el cambio
  // llega antes de que acabe el anterior, ninguna (reiniciarla dejaba el panel en blanco).
  const [entry, setEntry] = useState<"" | "switch" | "quick">("");
  const lastSwitch = useRef(-Infinity);
  const panelRef = useRef<HTMLDivElement>(null);
  const tabRefs = useRef<Record<string, HTMLButtonElement | null>>({});
  const navRef = useRef<HTMLDivElement>(null);
  const navInd = useSlidingIndicator<HTMLSpanElement>(navRef, section);

  const select = (id: SettingsSectionId, focus = false) => {
    if (id === section) return;
    const now = performance.now();
    setEntry(now - lastSwitch.current < 400 ? "quick" : "switch");
    lastSwitch.current = now;
    setSection(id);
    try {
      localStorage.setItem(SECTION_STORAGE_KEY, id);
    } catch {
      /* ignorar */
    }
    if (focus) tabRefs.current[id]?.focus();
  };

  useEffect(() => {
    if (panelRef.current) panelRef.current.scrollTop = 0;
  }, [section]);

  const onNavKey = (e: KeyboardEvent) => {
    let next: SettingsSectionId | null = null;
    if (e.key === "ArrowDown" || e.key === "ArrowRight") next = stepSection(section, 1);
    else if (e.key === "ArrowUp" || e.key === "ArrowLeft") next = stepSection(section, -1);
    else if (e.key === "Home") next = SETTINGS_SECTIONS[0].id;
    else if (e.key === "End") next = SETTINGS_SECTIONS[SETTINGS_SECTIONS.length - 1].id;
    if (!next) return;
    e.preventDefault();
    select(next, true);
  };

  const forget = async (id: string) => {
    try {
      await forgetMonitor(id);
      // Si falla solo la relectura, el aviso es el de la lista, no «no se pudo olvidar».
      await reloadKnown();
    } catch (e) {
      setError(String(e));
    }
  };

  const active = SETTINGS_SECTIONS.find((s) => s.id === section) ?? SETTINGS_SECTIONS[0];
  const connected = known?.filter((k) => k.connected).length ?? 0;

  return (
    <div className="dlg-backdrop" onClick={onClose}>
      <div
        ref={ref}
        className="dlg dlg-settings"
        role="dialog"
        aria-modal="true"
        aria-labelledby="settings-title"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="dlg-head">
          <div>
            <h2 id="settings-title">Ajustes</h2>
            <p>Preferencias de Display00</p>
          </div>
          <button className="dlg-close" onClick={onClose} aria-label="Cerrar" title="Cerrar (Esc)">
            <IconClose />
          </button>
        </div>

        <div className="settings-layout">
          <div ref={navRef} className="settings-nav" role="tablist" aria-orientation="vertical" aria-label="Apartados de ajustes" onKeyDown={onNavKey}>
            <span ref={navInd} className="settings-ind" aria-hidden="true" />
            {SETTINGS_SECTIONS.map((s) => (
              <button
                key={s.id}
                ref={(el) => { tabRefs.current[s.id] = el; }}
                id={`settings-tab-${s.id}`}
                role="tab"
                type="button"
                className="settings-tab"
                aria-selected={section === s.id}
                aria-controls="settings-panel"
                tabIndex={section === s.id ? 0 : -1}
                onClick={() => select(s.id)}
              >
                {s.label}
              </button>
            ))}
          </div>

          <div
            ref={panelRef}
            key={section}
            className={`settings-panel ${entry}`}
            id="settings-panel"
            role="tabpanel"
            tabIndex={0}
            aria-labelledby={`settings-tab-${section}`}
          >
            <header className="settings-panel-head">
              <h3>{active.label}</h3>
              <p>{active.description}</p>
            </header>

            {section === "apariencia" && (
              <>
                <section className="dlg-section">
                  <div className="dlg-section-head">
                    <h3>Estilo de interfaz</h3>
                  </div>
                  <div
                    className="segmented"
                    role="radiogroup"
                    aria-label="Estilo de interfaz"
                    style={{ "--seg-n": UI_STYLES.length, "--seg-i": UI_STYLES.findIndex((s) => s.id === uiStyle) } as React.CSSProperties}
                    onKeyDown={(e) =>
                      onRadioKey(
                        e,
                        UI_STYLES.findIndex((s) => s.id === uiStyle),
                        UI_STYLES.map(() => true),
                        (i) => setUiStyle(UI_STYLES[i].id),
                      )
                    }
                  >
                    {UI_STYLES.map((s) => (
                      <button
                        key={s.id}
                        type="button"
                        role="radio"
                        aria-checked={uiStyle === s.id}
                        tabIndex={uiStyle === s.id ? 0 : -1}
                        className={uiStyle === s.id ? "active" : ""}
                        title={s.description}
                        onClick={() => setUiStyle(s.id)}
                      >
                        {s.name}
                      </button>
                    ))}
                  </div>
                </section>
                <ThemeGallery value={theme} onChange={setTheme} />
              </>
            )}

            {section === "pantallas" && (
              <>
          <section className="dlg-section">
            <div className="dlg-card">
              <label className="toggle">
                <span className="toggle-text">
                  <strong>Autoconfiguración</strong>
                  <small>
                    Display00 se encarga de las pantallas: desactiva las reglas de monitores
                    anteriores (con copia de seguridad) y configura cada monitor al conectarlo
                    con su resolución, refresco, escala y posición recordados. Un monitor nuevo
                    arranca a su máxima resolución y tasa de refresco.
                  </small>
                </span>
                <input
                  type="checkbox"
                  checked={autoOn ?? false}
                  disabled={autoOn === null}
                  onChange={(e) => onRequestAuto(e.target.checked)}
                />
                <span className="toggle-track" />
              </label>
              <div className="dlg-row">
                <span className="toggle-text">
                  <strong>Restaurar configuración anterior</strong>
                  <small>Reactiva las reglas de monitores que Display00 desactivó.</small>
                </span>
                <button onClick={onRestore}>Restaurar…</button>
              </div>
            </div>
          </section>

          <section className="dlg-section">
            <div className="dlg-section-head">
              <h3>Monitores recordados</h3>
              {known && known.length > 0 && (
                <span className="dlg-count">
                  {known.length} en total · {connected} conectado{connected === 1 ? "" : "s"}
                </span>
              )}
            </div>
            {known === undefined ? (
              knownError ? (
                <p className="dlg-error" role="alert">{knownError}</p>
              ) : (
                <div className="mem-loading" role="status">
                  <span className="sr-only">Cargando los monitores recordados…</span>
                  <ul className="mem-list" aria-hidden="true">
                    {[0, 1].map((i) => (
                      <li key={i} className="mem-item mem-skel">
                        <span className="mem-icon" />
                        <span className="mem-main">
                          <i className="skel w40" />
                          <i className="skel w70" />
                        </span>
                      </li>
                    ))}
                  </ul>
                </div>
              )
            ) : known.length === 0 ? (
              <div className="mem-empty">
                <IconMonitor />
                Todavía no hay ninguno. Se irán guardando al conectarlos o al confirmar cambios.
              </div>
            ) : (
              <ul className="mem-list">
                {known.map((k) => (
                  <MemoryItem key={k.id} k={k} onForget={() => forget(k.id)} />
                ))}
              </ul>
            )}
          </section>

              </>
            )}

            {section === "actualizaciones" && <UpdatesSection {...upd} />}

            {section === "acerca" && (
              <>
          <section className="dlg-section">
            <div className="dlg-card">
              <dl className="about-list" aria-busy={sys === undefined}>
                <dt>Display00</dt>
                <dd>
                  v{version}
                  {" · "}
                  <button
                    className="ghost"
                    onClick={() =>
                      loadChangelog().then(setChangelog, (err) => upd.onToast(`No se pudo leer el historial: ${err}`, "error"))
                    }
                  >
                    Novedades
                  </button>
                </dd>
                {/* Mientras llega, las filas ya ocupan su sitio: «Repositorio» no salta al llegar. */}
                {sys === undefined &&
                  ["Hyprland", "Configuración", "Archivo de monitores", "Servicio"].map((t) => (
                    <Fragment key={t}>
                      <dt>{t}</dt>
                      <dd><i className="skel" /></dd>
                    </Fragment>
                  ))}
                {sys && (
                  <>
                    <dt>Hyprland</dt>
                    <dd>{sys.hyprlandVersion || "desconocida"}</dd>
                    <dt>Configuración</dt>
                    <dd>{sys.flavor === "lua" ? "Lua" : "Clásico (hyprland.conf)"}</dd>
                    <dt>Archivo de monitores</dt>
                    <dd className="mono">{sys.include.file}</dd>
                    <dt>Servicio</dt>
                    <dd>
                      {sys.serviceMode === "managed"
                        ? "systemd · gestionado por el paquete del sistema"
                        : sys.serviceMode === "systemd"
                          ? "systemd · no gestionado por el paquete"
                          : sys.include.included && sys.hyprlandAutostart === false
                            ? "Sin systemd: no se pudo añadir el arranque al archivo de monitores (¿es de solo lectura?), así que no arrancará solo con Hyprland"
                            : sys.include.included
                              ? "Sin systemd: arranca con Hyprland (desde el archivo de monitores)"
                              : "Sin systemd: activa el include del archivo de monitores para que arranque solo con Hyprland"}
                      {sys.daemonRunning !== undefined && ` · ${daemonState(sys.daemonRunning, sys.daemonError)}`}
                    </dd>
                  </>
                )}
                <dt>Repositorio</dt>
                <dd className="mono">
                  <a
                    href="https://github.com/mmgonzalez66/Display00"
                    target="_blank"
                    rel="noreferrer"
                    onClick={(e) => {
                      e.preventDefault();
                      openRepo().catch((err) => upd.onToast(String(err), "error"));
                    }}
                  >
                    https://github.com/mmgonzalez66/Display00
                  </a>
                </dd>
              </dl>
            </div>
          </section>

              </>
            )}

            {(error || (section === "pantallas" && known !== undefined && knownError)) && (
              <p className="dlg-error" role="alert">{error ?? knownError}</p>
            )}
          </div>
        </div>

        <div className="dlg-foot">
          <span className="dlg-hint">
            Se guarda al momento · <kbd>Esc</kbd> para cerrar
          </span>
          <button className="primary" onClick={onClose}>
            Listo
          </button>
        </div>
      </div>
      {changelog && <WhatsNew mode="history" entries={changelog} onClose={() => setChangelog(null)} />}
    </div>
  );
}
