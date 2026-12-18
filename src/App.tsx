import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { ConfirmDialog } from "./components/ConfirmDialog";
import { LayoutCanvas } from "./components/LayoutCanvas";
import { friendlyName, MonitorPanel } from "./components/MonitorPanel";
import {
  IconArrange,
  IconAuto,
  IconCode,
  IconKeyboard,
  IconUndo,
  IconLaptop,
  IconMonitor,
  IconMoon,
  IconRefresh,
  IconSettings,
  IconSun,
} from "./components/icons";
import { useTheme } from "./lib/theme";
import { getTheme } from "./lib/themes";
import { ThemeQuickMenu } from "./components/ThemePicker";
import { ShortcutsDialog } from "./components/ShortcutsDialog";
import { DisableAutoDialog, EnableAutoDialog, RestoreDialog } from "./components/AutoConfigDialogs";
import { NoHyprland } from "./components/NoHyprland";
import { Onboarding } from "./components/Onboarding";
import { SettingsDialog } from "./components/SettingsDialog";
import { IncludeBanner } from "./components/IncludeBanner";
import {
  applyMonitors,
  autoPlan,
  confirmApply,
  getMonitors,
  getSettings,
  restorePreviousConfig,
  updateStatus,
  setAutoConfigure,
  takeover,
  previewConfig,
  relaunchApp,
  revertApply,
} from "./lib/api";
import { isNoHyprland, restoreSummary, takeoverSummary } from "./lib/conflicts";
import { showUpdatePill } from "./lib/updates";
import { INCLUDE_DISMISSED_KEY, includeKey, showIncludeNotice } from "./lib/includeNotice";
import { arrange, layoutProblem } from "./lib/layout";
import { settle } from "./lib/snap";
import { reflowsLayout, settleMonitor } from "./lib/reflow";
import { systemInfo } from "./lib/api";
import { isInternal, logicalSize, type ConfigPreview, type Monitor, type SystemInfo, type UpdateStatus } from "./lib/types";
import { WhatsNew } from "./components/WhatsNew";
import { markSeen, parseChangelog, whatsNewToShow, type ChangelogEntry } from "./lib/changelog";
import changelogMd from "../CHANGELOG.md?raw";
import pkg from "../package.json";
import { focusSelectedMonitor, useDialog } from "./lib/useDialog";
import { useSlidingIndicator } from "./lib/useSlidingIndicator";
import { arrowsMoveMonitor } from "./lib/keys";
import { editable, mergeMonitors, sameMonitors } from "./lib/merge";
import "./App.css";

export default function App() {
  const [theme, setTheme] = useTheme();
  const [monitors, setMonitors] = useState<Monitor[]>([]);
  const [original, setOriginal] = useState<Monitor[]>([]);
  const originalRef = useRef<Monitor[]>([]);
  const hyprDown = useRef(false); // la pantalla "Hyprland no está en ejecución" está visible
  // Hasta que se pinta el arranque, el último aviso de "monitors-changed" (más reciente que la
  // lectura del arranque, que espera también a sistema y ajustes) se guarda aquí.
  const booted = useRef(false);
  const early = useRef<Monitor[] | null>(null);
  const [selected, setSelected] = useState<number | null>(null);
  // Sentido del último cambio de pantalla (1: hacia la derecha, -1: izquierda): el panel
  // entra desde ese lado.
  const [dir, setDir] = useState<1 | -1 | 0>(0);
  const [error, setError] = useState<string | null>(null);
  const [toast, setToast] = useState<{ msg: string; kind: "ok" | "error" } | null>(null);
  const [loaded, setLoaded] = useState(false);
  const [fitKey, setFitKey] = useState(0); // fuerza reencuadrar el lienzo
  const [showKeys, setShowKeys] = useState(false);
  const history = useRef<{ stack: Monitor[][]; last: number }>({ stack: [], last: 0 });
  const [canUndo, setCanUndo] = useState(false);
  const monitorsRef = useRef<Monitor[]>([]);
  monitorsRef.current = monitors;
  const nudgeTimer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const [nudging, setNudging] = useState(false); // flechas: la tarjeta sigue sin deslizarse
  const [preview, setPreview] = useState<ConfigPreview | null>(null);
  const [format, setFormat] = useState<"lua" | "conf">("lua");
  const [pending, setPending] = useState<number | null>(null); // segundos para revertir
  const [busy, setBusy] = useState(false);
  const [showSettings, setShowSettings] = useState(false);
  const [settingsSection, setSettingsSection] = useState<"apariencia" | "actualizaciones" | undefined>();
  const [themeMenu, setThemeMenu] = useState(false);
  const themeBtn = useRef<HTMLButtonElement>(null);
  const [sysInfo, setSysInfo] = useState<SystemInfo | null>(null);
  const [autoOn, setAutoOn] = useState<boolean | null>(null);
  const [upd, setUpd] = useState<UpdateStatus | null>(null);
  const [autoUpdate, setAutoUpdate] = useState(true);
  const [updateReady, setUpdateReady] = useState(false); // nueva versión instalada: reiniciar
  const [autoDlg, setAutoDlg] = useState<"enable" | "disable" | "restore" | null>(null);
  const [onboarded, setOnboarded] = useState(false);
  const [retrying, setRetrying] = useState(false);
  const [includeDismissed, setIncludeDismissed] = useState(() =>
    localStorage.getItem(INCLUDE_DISMISSED_KEY),
  );
  const [includeHidden, setIncludeHidden] = useState(false); // descartado en esta sesión
  const changelog = useMemo(() => parseChangelog(changelogMd), []);
  const [whatsNew, setWhatsNew] = useState<ChangelogEntry[] | null>(null);
  const whatsNewChecked = useRef(false);
  const refreshSys = useCallback(() => {
    systemInfo().then(setSysInfo).catch(() => {});
  }, []);

  const flash = useCallback(
    (msg: string, kind: "ok" | "error" = "ok") => setToast({ msg, kind }),
    [],
  );
  // Ajustes ilegibles: se usan los valores por defecto y lo próximo que se guarde los
  // reemplazará (con copia del archivo roto). Que no pase sin que el usuario lo sepa.
  const settingsError = sysInfo?.settingsError;
  useEffect(() => {
    if (settingsError) {
      flash(
        `No se pudieron leer tus ajustes (${settingsError}). Se usan los valores por defecto; al guardar un cambio se conservará una copia del archivo.`,
        "error",
      );
    }
  }, [settingsError, flash]);
  const fail = useCallback(
    (e: unknown) => {
      const msg = String(e);
      if (isNoHyprland(msg)) setError(msg);
      flash(msg, "error");
    },
    [flash],
  );

  const resetHistory = useCallback(() => {
    history.current = { stack: [], last: 0 };
    setCanUndo(false);
  }, []);

  const showMonitors = useCallback(
    (ms: Monitor[]) => {
      setMonitors(ms);
      setOriginal(ms);
      originalRef.current = ms;
      resetHistory();
      setFitKey((k) => k + 1);
      setSelected((s) =>
        ms.some((m) => m.id === s) ? s : (ms.find((m) => m.focused)?.id ?? ms[0]?.id ?? null),
      );
      setError(null);
    },
    [resetHistory],
  );

  const load = useCallback(async () => {
    try {
      showMonitors(await getMonitors());
    } catch (e) {
      setError(String(e));
    } finally {
      setLoaded(true);
    }
  }, [showMonitors]);

  // Arranque: lo que decide la disposición (pantallas, aviso de include, botón de
  // autoconfiguración y pastilla de versión) se pinta en un solo paso. Si cada respuesta
  // llegara por su lado, empujaría lo que ya se ve: pestañas, lienzo y panel.
  useEffect(() => {
    let live = true;
    const upd = updateStatus(); // si falta el comando, queda oculto
    // Sin una consulta guardada, update_status pregunta a GitHub: no esperar a la red.
    const updSoon = Promise.race([upd, new Promise<undefined>((r) => setTimeout(r, 300))]);
    Promise.all([
      getMonitors().then(
        (ms) => ({ ms }),
        (e: unknown) => ({ err: String(e) }),
      ),
      systemInfo(),
      getSettings().catch(() => null),
      updSoon,
    ]).then(([m, info, s, u]) => {
      if (!live) return;
      booted.current = true;
      const ms = early.current ?? ("ms" in m ? m.ms : null);
      if (ms) showMonitors(ms);
      else if ("err" in m) setError(m.err);
      setLoaded(true);
      setSysInfo(info);
      if (s) {
        setAutoOn(s.autoConfigure);
        if (typeof s.autoUpdate === "boolean") setAutoUpdate(s.autoUpdate);
      }
      if (u !== undefined) setUpd(u);
      else upd.then((v) => live && setUpd(v));
    });
    return () => {
      live = false;
    };
  }, [showMonitors]);

  // Tiempo real: el backend avisa cuando cambia algo en Hyprland.
  useEffect(() => {
    const un = listen<Monitor[]>("monitors-changed", (e) => {
      const next = e.payload;
      if (!booted.current) {
        early.current = next;
        return;
      }
      // Sin cambios reales (p. ej. el primer aviso tras el arranque): no re-renderizar.
      if (!hyprDown.current && sameMonitors(originalRef.current, next)) return;
      // Capturar el estado anterior ANTES: el actualizador de setMonitors se ejecuta más
      // tarde, cuando originalRef ya apunta a `next`.
      const prev = originalRef.current;
      if (hyprDown.current) {
        // Hyprland ha vuelto: salir de la pantalla de error sin esperar a "Reintentar".
        setError(null);
        refreshSys();
      }
      setMonitors((cur) => mergeMonitors(cur, prev, next));
      setOriginal(next);
      originalRef.current = next;
      setSelected((s) =>
        next.some((m) => m.id === s) ? s : (next.find((m) => m.focused)?.id ?? next[0]?.id ?? null),
      );
    });
    return () => {
      un.then((f) => f());
    };
  }, [refreshSys]);

  // El backend revierte solo si no se confirma a tiempo.
  useEffect(() => {
    const un = listen<string | null>("apply-reverted", (e) => {
      setPending(null);
      if (e.payload) setError(`Error al revertir: ${e.payload}`);
      else flash("Cambios revertidos: no se confirmaron a tiempo");
      load();
    });
    return () => {
      un.then((f) => f());
    };
  }, [load, flash]);

  // Red de seguridad: si el aviso de reversión del backend no llegara, no dejar el
  // diálogo atascado con la cuenta atrás a cero.
  useEffect(() => {
    if (pending === null) return;
    const t = setTimeout(() => {
      setPending(null);
      load();
    }, (pending + 20) * 1000);
    return () => clearTimeout(t);
  }, [pending !== null, load]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    if (!toast) return;
    const t = setTimeout(() => setToast(null), toast.kind === "error" ? 9000 : 3500);
    return () => clearTimeout(t);
  }, [toast]);

  const current = useMemo(() => monitors.find((m) => m.id === selected) ?? null, [monitors, selected]);
  const currentOriginal = useMemo(() => original.find((o) => o.id === selected), [original, selected]);

  const dirty = useMemo(() => {
    if (monitors.length !== original.length) return false;
    return monitors.some((m, i) => editable(m) !== editable(original[i]));
  }, [monitors, original]);

  /** Guarda una instantánea para deshacer; los cambios seguidos (arrastre, teclas) se agrupan. */
  const checkpoint = useCallback(() => {
    const h = history.current;
    const now = Date.now();
    if (now - h.last > 700) {
      h.stack.push(monitorsRef.current);
      if (h.stack.length > 50) h.stack.shift();
      setCanUndo(true);
    }
    h.last = now;
  }, []);

  const undo = () => {
    const prev = history.current.stack.pop();
    history.current.last = 0;
    setCanUndo(history.current.stack.length > 0);
    if (!prev) return;
    // Si entretanto se conectó/desconectó una pantalla, la instantánea ya no es válida.
    const cur = monitorsRef.current;
    if (prev.length !== cur.length || prev.some((m, i) => m.id !== cur[i].id)) {
      resetHistory();
      return;
    }
    setMonitors(prev);
  };

  const discard = () => {
    // Se puede deshacer (Ctrl+Z) por si Esc se pulsó sin querer.
    history.current.last = 0;
    checkpoint();
    setMonitors(originalRef.current);
    setFitKey((k) => k + 1);
  };

  const update = useCallback((id: number, patch: Partial<Monitor>) => {
    checkpoint();
    setMonitors((ms) => {
      const target = ms.find((m) => m.id === id);
      const next = ms.map((m) => {
        if (m.id === id) return { ...m, ...patch };
        // Si se desactiva una pantalla, las que la duplicaban vuelven a extender.
        if (patch.disabled && target && m.mirror === target.name) return { ...m, mirror: null };
        return m;
      });
      // Otro tamaño (escala, modo, rotación) o reactivarla: sin hueco ni solapamiento.
      return reflowsLayout(patch) ? settleMonitor(next, id) : next;
    });
  }, [checkpoint]);

  const onMove = useCallback((id: number, x: number, y: number) => update(id, { x, y }), [update]);
  /** Selección por el usuario (pestaña o tarjeta): recuerda el sentido para la animación. */
  const selectedRef = useRef(selected);
  selectedRef.current = selected;
  const choose = useCallback((id: number) => {
    if (selectedRef.current === id) return;
    const ms = monitorsRef.current;
    const from = ms.findIndex((m) => m.id === selectedRef.current);
    const to = ms.findIndex((m) => m.id === id);
    setDir(from < 0 || to < 0 ? 0 : to > from ? 1 : -1);
    setSelected(id);
  }, []);
  const tabsRef = useRef<HTMLElement>(null);
  const tabInd = useSlidingIndicator<HTMLSpanElement>(
    tabsRef,
    selected,
    monitors.map((m) => `${m.id}:${friendlyName(m)}:${m.disabled}`).join(),
  );
  const selectedId = current?.id;
  const onPanelChange = useCallback(
    (p: Partial<Monitor>) => selectedId !== undefined && update(selectedId, p),
    [update, selectedId],
  );

  const organize = () => {
    const placed = arrange(
      monitors.map((m) => ({ ...logicalSize(m), id: m.id, name: m.name, x: m.x, y: m.y, disabled: m.disabled, mirror: m.mirror })),
    );
    if (placed.size === 0) return;
    checkpoint();
    setMonitors((ms) => ms.map((m) => (placed.has(m.id) ? { ...m, ...placed.get(m.id)! } : m)));
    setFitKey((k) => k + 1);
    flash("Pantallas organizadas una junto a otra");
  };

  const problem = useMemo(() => layoutProblem(monitors), [monitors]);

  const apply = async (list: Monitor[] = monitors) => {
    if (pending !== null) return; // ya hay una prueba en curso
    const p = layoutProblem(list);
    if (p) {
      flash(p, "error");
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const { revertIn } = await applyMonitors(list);
      setPending(revertIn);
    } catch (e) {
      fail(e);
    } finally {
      setBusy(false);
    }
  };

  // El diálogo devuelve el foco a «Aplicar cambios», pero la barra desaparece al recargar:
  // que no se quede fuera de todo (en <body>).
  const keepFocus = () =>
    requestAnimationFrame(() => {
      if (document.activeElement === document.body) focusSelectedMonitor();
    });

  const keep = async () => {
    setPending(null);
    try {
      const path = await confirmApply();
      flash(`Guardado en ${path}`);
      await load();
    } catch (e) {
      fail(e);
    }
    keepFocus();
  };

  const revert = async () => {
    setPending(null);
    try {
      await revertApply();
      flash("Cambios revertidos");
      await load();
    } catch (e) {
      fail(e);
    }
    keepFocus();
  };

  /** Toma el control: desactiva reglas previas, activa la autoconfiguración y calcula el plan. */
  const doTakeover = async (): Promise<Monitor[] | null> => {
    const r = await takeover();
    // El comando ya guarda el ajuste y arranca el servicio (si falla, lo avisa en `warning`).
    setAutoOn(r.autoConfigure);
    flash(takeoverSummary(r), r.warning ? "error" : "ok");
    try {
      return await autoPlan();
    } catch (e) {
      fail(e);
      return null;
    }
  };

  /** Carga el plan en el editor y lo aplica (aparece el aviso de 15 s). */
  const applyPlan = async (plan: Monitor[] | null) => {
    if (!plan || plan.length === 0) return;
    setMonitors(plan);
    resetHistory();
    setFitKey((k) => k + 1);
    await apply(plan);
  };

  const requestAuto = (enable: boolean) => setAutoDlg(enable ? "enable" : "disable");

  const restore = async () => {
    const n = await restorePreviousConfig();
    setAutoOn(false);
    flash(`Configuración anterior restaurada: ${restoreSummary(n)}`);
  };

  const disableOnly = async () => {
    setAutoOn((await setAutoConfigure(false)).autoConfigure);
    flash("Autoconfiguración desactivada");
  };

  const retry = async () => {
    setRetrying(true);
    refreshSys();
    await load();
    setTimeout(() => setRetrying(false), 400);
  };

  const showPreview = async () => {
    try {
      setPreview(await previewConfig(monitors));
    } catch (e) {
      fail(e);
    }
  };

  // Atajos de teclado. `act` siempre apunta a las funciones del último render.
  const act = useRef({ apply: () => {}, discard: () => {}, undo: () => {}, nudge: (_dx: number, _dy: number) => {} });
  const showOnboarding = !!sysInfo?.firstRun && !onboarded && sysInfo.hyprlandRunning !== false;
  const modalOpen = showSettings || autoDlg !== null || showOnboarding || !!preview || showKeys || pending !== null || !!whatsNew || themeMenu;

  // Nueva versión instalada (por el daemon en segundo plano o desde Ajustes): reiniciar la
  // app sola en cuanto no haya trabajo a medias. Al volver a abrirse muestra las novedades.
  useEffect(() => {
    const un = listen("app-updated", () => setUpdateReady(true));
    return () => {
      un.then((f) => f());
    };
  }, []);
  const relaunchBlocked = dirty || busy || pending !== null || autoDlg !== null || showOnboarding || !!preview;
  const toldWaiting = useRef(false);
  useEffect(() => {
    if (!updateReady) return;
    if (relaunchBlocked) {
      if (!toldWaiting.current) {
        toldWaiting.current = true;
        flash("Nueva versión instalada: Display00 se reiniciará al terminar los cambios");
      }
      return;
    }
    flash("Nueva versión instalada: reiniciando Display00…");
    const t = setTimeout(() => {
      relaunchApp().catch((e) => {
        setUpdateReady(false);
        flash(`Actualizado, pero no se pudo reiniciar solo (${String(e)}): ciérralo y ábrelo de nuevo`, "error");
      });
    }, 1500);
    return () => clearTimeout(t);
  }, [updateReady, relaunchBlocked, flash]);
  // Novedades tras actualizar: una sola vez por arranque, sin solaparse con otros modales.
  useEffect(() => {
    if (!sysInfo || whatsNewChecked.current) return;
    if (sysInfo.firstRun) {
      whatsNewChecked.current = true;
      markSeen(localStorage, pkg.version);
      return;
    }
    if (modalOpen) return;
    whatsNewChecked.current = true;
    const e = whatsNewToShow(localStorage, changelog, pkg.version, false);
    if (e.length > 0) setWhatsNew(e);
  }, [sysInfo, modalOpen, changelog]);
  act.current = {
    apply: () => void (dirty && !busy && !problem && apply()),
    discard: () => void (dirty && !busy && discard()),
    undo,
    nudge: (dx, dy) => {
      const me = monitorsRef.current.find((m) => m.id === selected);
      if (!me || me.disabled || me.mirror) return;
      update(me.id, { x: me.x + dx, y: me.y + dy });
      setNudging(true);
      // Al dejar de pulsar, se recoloca para que no quede suelta ni solapada; esa recolocación
      // sí se desliza (se quita `nudging` en el mismo render).
      clearTimeout(nudgeTimer.current);
      nudgeTimer.current = setTimeout(() => {
        setNudging(false);
        const ms = monitorsRef.current;
        const t = ms.find((m) => m.id === me.id);
        if (!t) return;
        const others = ms.filter((o) => o.id !== t.id && !o.mirror && !o.disabled).map((o) => ({ x: o.x, y: o.y, ...logicalSize(o) }));
        const p = settle({ x: t.x, y: t.y, ...logicalSize(t) }, others);
        if (p.x !== t.x || p.y !== t.y) update(t.id, p);
      }, 600);
    },
  };

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      // Un menú o diálogo ya atendió la tecla (p. ej. ↑/↓ en el menú de tema).
      if (modalOpen || e.defaultPrevented) return;
      const el = e.target as HTMLElement;
      const typing = /^(INPUT|SELECT|TEXTAREA)$/.test(el.tagName);
      const mod = e.ctrlKey || e.metaKey;
      if (mod && (e.key === "Enter" || e.key.toLowerCase() === "s")) {
        e.preventDefault();
        act.current.apply();
      } else if (mod && e.key.toLowerCase() === "z" && !typing) {
        e.preventDefault();
        act.current.undo();
      } else if (e.key === "Escape" && !typing) {
        act.current.discard();
      } else if (e.key.startsWith("Arrow") && arrowsMoveMonitor(el) && !mod && !e.altKey) {
        const d = e.shiftKey ? 100 : 10;
        const v = { ArrowLeft: [-d, 0], ArrowRight: [d, 0], ArrowUp: [0, -d], ArrowDown: [0, d] }[e.key];
        if (v) {
          e.preventDefault();
          act.current.nudge(v[0], v[1]);
        }
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [modalOpen]);

  useEffect(() => () => clearTimeout(nudgeTimer.current), []);


  const noHyprland = sysInfo?.hyprlandRunning === false || (!!error && isNoHyprland(error));
  hyprDown.current = noHyprland;
  if (noHyprland) {
    return (
      <div className="app">
        <NoHyprland onRetry={retry} busy={retrying} />
      </div>
    );
  }

  return (
    <div className="app">
      <header className="topbar">
        <div className="brand">
          <img className="logo" src="/logo.svg" alt="" draggable={false} />
          <h1>Display00</h1>
        </div>

        <nav
          ref={tabsRef}
          className="monitor-tabs"
          aria-label="Pantallas"
          // Vacía (arrancando) sería una franja que luego crece: no se pinta hasta tener pestañas.
          style={monitors.length ? undefined : { visibility: "hidden" }}
        >
          <span ref={tabInd} className="tab-ind" aria-hidden="true" />
          {monitors.map((m) => (
            <button
              key={m.id}
              className={`tab ${m.id === selected ? "active" : ""} ${m.disabled ? "off" : ""}`}
              onClick={() => choose(m.id)}
              title={m.description || friendlyName(m)}
              aria-label={`${friendlyName(m)}${m.disabled ? ", desactivada" : ""}`}
              aria-current={m.id === selected ? "true" : undefined}
            >
              {isInternal(m) ? <IconLaptop /> : <IconMonitor />}
              <span>{friendlyName(m)}</span>
            </button>
          ))}
        </nav>

        <div className="actions">
          {showUpdatePill(upd, autoUpdate) && (
            <button
              className="update-pill"
              onClick={() => {
                setSettingsSection("actualizaciones");
                setShowSettings(true);
              }}
              title="Ver en Ajustes"
            >
              Nueva versión v{upd!.latest!.replace(/^v/, "")} disponible
            </button>
          )}
          {/* Siempre presente y del mismo ancho (la etiqueta reserva la más larga): si apareciera
              al llegar los ajustes, o cambiara de ancho, desplazaría las pestañas. */}
          <button
            className={`auto-btn ${autoOn ? "on" : ""}`}
            onClick={() => autoOn !== null && requestAuto(!autoOn)}
            disabled={autoOn === null}
            title={
              autoOn === null
                ? undefined
                : autoOn
                  ? "Autoconfiguración activada: Display00 gestiona las pantallas"
                  : "Activar la autoconfiguración"
            }
            aria-label={
              autoOn === null ? "Autoconfiguración" : `Autoconfiguración: ${autoOn ? "activada" : "desactivada"}`
            }
          >
            <IconAuto />
            <span className="auto-long">Autoconfiguración</span>
            <span className="auto-short">Auto</span>
            <span className="auto-state">
              <span className="auto-labels">
                <span>{autoOn === null ? "" : autoOn ? "Activada" : "Desactivada"}</span>
                <span aria-hidden="true" data-sizer="">Desactivada</span>
              </span>
            </span>
          </button>
          <span className="sep" />
          <button
            className="icon"
            onClick={organize}
            disabled={monitors.length < 2}
            title="Organizar: colocar las pantallas activas una junto a otra"
            aria-label="Organizar pantallas"
          >
            <IconArrange />
          </button>
          <button
            className="icon"
            onClick={undo}
            disabled={!canUndo}
            title="Deshacer (Ctrl+Z)"
            aria-label="Deshacer"
          >
            <IconUndo />
          </button>
          <span className="sep" />
          <button className="icon" onClick={showPreview} title="Ver la configuración generada" aria-label="Ver la configuración generada">
            <IconCode />
          </button>
          <button className="icon" onClick={load} title="Volver a leer las pantallas" aria-label="Volver a leer las pantallas">
            <IconRefresh />
          </button>
          <span className="sep" />
          <button className="icon" onClick={() => setShowKeys(true)} title="Atajos de teclado" aria-label="Atajos de teclado">
            <IconKeyboard />
          </button>
          <button
            ref={themeBtn}
            className="icon"
            onClick={() => setThemeMenu((v) => !v)}
            title={`Tema: ${theme === "system" ? "Sistema" : (getTheme(theme)?.name ?? theme)}`}
            aria-label="Cambiar tema"
            aria-haspopup="menu"
            aria-expanded={themeMenu}
          >
            {theme === "system" ? <IconAuto /> : getTheme(theme)?.scheme === "light" ? <IconSun /> : <IconMoon />}
          </button>
          <button
            className="icon"
            onClick={() => {
              setSettingsSection(undefined);
              setShowSettings(true);
            }}
            title="Ajustes" aria-label="Ajustes">
            <IconSettings />
          </button>
        </div>
      </header>

      {error && (
        <div className="error" role="alert">
          <span>{error}</span>
          <button onClick={load}>Reintentar</button>
          <button className="ghost" onClick={() => setError(null)} aria-label="Cerrar aviso">
            ✕
          </button>
        </div>
      )}

      {sysInfo && !includeHidden && showIncludeNotice(sysInfo.include, includeDismissed) && (
        <IncludeBanner
          info={sysInfo}
          onDone={refreshSys}
          onDismiss={() => {
            setIncludeHidden(true);
            // Solo de lectura: se recuerda para los próximos arranques (ver showIncludeNotice).
            if (!sysInfo.include.writable) {
              const k = includeKey(sysInfo.include);
              localStorage.setItem(INCLUDE_DISMISSED_KEY, k);
              setIncludeDismissed(k);
            }
          }}
          onToast={flash}
        />
      )}

      {/* Hasta que llega el arranque no se pinta: el aviso de include, que llega con él, lo
          desplazaría. */}
      {loaded && (
        <main className="content" data-dir={dir}>
          <LayoutCanvas
            monitors={monitors}
            fitKey={fitKey}
            nudging={nudging}
            onRetry={load}
            selected={selected}
            onSelect={choose}
            onMove={onMove}
          />
          {current && (
            <MonitorPanel
              key={current.id}
              monitor={current}
              original={currentOriginal}
              monitors={monitors}
              onChange={onPanelChange}
            />
          )}
        </main>
      )}

      {(dirty || busy) && (
        <div className="action-bar">
          <span className={problem ? "warn" : undefined}>{problem ?? "Tienes cambios sin aplicar"}</span>
          <button onClick={discard} disabled={busy} title="Descartar (Esc)">
            Descartar
          </button>
          <button className="primary" disabled={busy || !!problem} onClick={() => apply()} title="Aplicar (Ctrl+Intro)">
            {busy ? "Aplicando…" : "Aplicar cambios"}
          </button>
        </div>
      )}

      {toast && (
        <div
          className={`toast ${toast.kind}`}
          role={toast.kind === "error" ? "alert" : "status"}
          onClick={() => setToast(null)}
        >
          {toast.msg}
        </div>
      )}

      {whatsNew && (
        <WhatsNew
          mode="update"
          entries={whatsNew}
          all={changelog}
          onClose={() => {
            markSeen(localStorage, pkg.version);
            setWhatsNew(null);
          }}
        />
      )}

      {themeMenu && (
        <ThemeQuickMenu
          value={theme}
          onChange={setTheme}
          anchor={themeBtn.current}
          onClose={() => setThemeMenu(false)}
          onMore={() => {
            setSettingsSection("apariencia");
            setShowSettings(true);
          }}
        />
      )}

      {showKeys && <ShortcutsDialog onClose={() => setShowKeys(false)} />}

      {showSettings && (
        <SettingsDialog
          onClose={() => setShowSettings(false)}
          initialSection={settingsSection}
          autoOn={autoOn}
          onRequestAuto={requestAuto}
          onRestore={() => setAutoDlg("restore")}
          update={upd}
          onUpdate={setUpd}
          autoUpdate={autoUpdate}
          onAutoUpdate={setAutoUpdate}
          onInstalled={() => setUpdateReady(true)}
          onToast={flash}
          changelog={changelog}
        />
      )}

      {autoDlg === "enable" && (
        <EnableAutoDialog
          onClose={() => setAutoDlg(null)}
          onConfirm={async () => {
            const plan = await doTakeover();
            setAutoDlg(null);
            await applyPlan(plan);
          }}
        />
      )}
      {autoDlg === "disable" && (
        <DisableAutoDialog onClose={() => setAutoDlg(null)} onDisable={disableOnly} onRestore={restore} />
      )}
      {autoDlg === "restore" && <RestoreDialog onClose={() => setAutoDlg(null)} onConfirm={restore} />}

      {showOnboarding && sysInfo && (
        <Onboarding
          info={sysInfo}
          monitors={monitors}
          onTakeover={async () => (await doTakeover()) ?? []}
          onFinish={(plan) => {
            setOnboarded(true);
            refreshSys();
            void applyPlan(plan && plan.length ? plan : null);
          }}
          onError={(msg) => flash(msg, "error")}
        />
      )}

      {pending !== null && (
        <ConfirmDialog seconds={pending} onKeep={keep} onRevert={revert} />
      )}

      {preview && (
        <PreviewDialog
          preview={preview}
          format={format}
          onFormat={setFormat}
          onClose={() => setPreview(null)}
          onCopy={() =>
            navigator.clipboard
              .writeText(preview[format])
              .then(() => flash("Copiado al portapapeles"), fail)
          }
        />
      )}
    </div>
  );
}

/** Vista previa de la configuración generada (diálogo accesible: foco atrapado, Esc cierra). */
function PreviewDialog({
  preview,
  format,
  onFormat,
  onClose,
  onCopy,
}: {
  preview: ConfigPreview;
  format: "lua" | "conf";
  onFormat: (f: "lua" | "conf") => void;
  onClose: () => void;
  onCopy: () => void;
}) {
  const ref = useDialog<HTMLDivElement>(onClose);
  const tabsRef = useRef<HTMLDivElement>(null);
  const ind = useSlidingIndicator<HTMLSpanElement>(tabsRef, format);
  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div
        ref={ref}
        className="modal"
        role="dialog"
        aria-modal="true"
        aria-labelledby="preview-title"
        onClick={(e) => e.stopPropagation()}
      >
        <header>
          <h2 id="preview-title">Configuración generada</h2>
          <div ref={tabsRef} className="tabs">
            <span ref={ind} className="tab-ind" aria-hidden="true" />
            <button className={format === "lua" ? "active" : ""} aria-pressed={format === "lua"} onClick={() => onFormat("lua")}>
              monitors.lua
            </button>
            <button className={format === "conf" ? "active" : ""} aria-pressed={format === "conf"} onClick={() => onFormat("conf")}>
              monitors.conf
            </button>
          </div>
        </header>
        <pre key={format}>{preview[format]}</pre>
        <footer>
          <button onClick={onCopy}>Copiar</button>
          <button className="primary" autoFocus onClick={onClose}>
            Cerrar
          </button>
        </footer>
      </div>
    </div>
  );
}
