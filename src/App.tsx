import {
  type ComponentProps,
  lazy,
  type ReactNode,
  Suspense,
  useCallback,
  useEffect,
  useEffectEvent,
  useMemo,
  useRef,
  useState,
} from "react";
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
import { NoHyprland } from "./components/NoHyprland";
import { DialogBoundary } from "./components/ErrorBoundary";
import { IncludeBanner } from "./components/IncludeBanner";
import {
  applyMonitors,
  autoPlan,
  confirmApply,
  getMonitors,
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
import { arrange, duplicateLabels, layoutProblem } from "./lib/layout";
import { settle } from "./lib/snap";
import { reflowsLayout, settleMonitor } from "./lib/reflow";
import { settingsCache, sysInfoCache } from "./lib/backendCache";
import { isInternal, logicalSize, type ConfigPreview, type Monitor, type SystemInfo, type UpdateStatus } from "./lib/types";
import { hasUnseenVersion, markSeen, parseChangelog, whatsNewToShow, type ChangelogEntry } from "./lib/changelog";
import { focusSelectedMonitor, useDialog } from "./lib/useDialog";
import { useSlidingIndicator } from "./lib/useSlidingIndicator";
import { arrowsMoveMonitor } from "./lib/keys";
import { editable, mergeMonitors, sameMonitors } from "./lib/merge";
import "./App.css";

/** Versión de package.json, que pone Vite (`define` en vite.config.ts). */
declare const __APP_VERSION__: string;
const VERSION = __APP_VERSION__;

// Lo que no se ve al arrancar va en fragmentos aparte (React.lazy): diálogos, menú de tema y
// el historial (CHANGELOG.md, ~25 kB), que solo se lee si hay novedades o se abre Ajustes.
let changelogLoad: Promise<ChangelogEntry[]> | undefined;
const loadChangelog = () =>
  (changelogLoad ??= import("../CHANGELOG.md?raw").then(
    (m) => parseChangelog(m.default),
    (e: unknown) => {
      changelogLoad = undefined; // un fallo pasajero no deja Novedades rota hasta reiniciar
      throw e;
    },
  ));
// Ajustes y el menú de tema se precargan al pasar por encima o al enfocar su botón. Si ya están,
// se pintan en el mismo render: un componente lazy suspende siempre la primera vez, y React 19
// tarda unos 300 ms en mostrar lo que sale de un Suspense. Se elige al montar (useState): cambiar
// de tipo con el diálogo abierto lo volvería a montar y perdería su estado.
let settingsMod: typeof import("./components/SettingsDialog") | undefined;
let themeMenuMod: typeof import("./components/ThemePicker") | undefined;
const loadSettings = () => import("./components/SettingsDialog").then((m) => (settingsMod = m));
const loadThemeMenu = () => import("./components/ThemePicker").then((m) => (themeMenuMod = m));
const LazySettings = lazy(() => loadSettings().then((m) => ({ default: m.SettingsDialog })));
const LazyThemeMenu = lazy(() => loadThemeMenu().then((m) => ({ default: m.ThemeQuickMenu })));
function SettingsDialog(p: ComponentProps<typeof LazySettings>) {
  const [C] = useState(() => settingsMod?.SettingsDialog ?? LazySettings);
  return <C {...p} />;
}
function ThemeQuickMenu(p: ComponentProps<typeof LazyThemeMenu>) {
  const [C] = useState(() => themeMenuMod?.ThemeQuickMenu ?? LazyThemeMenu);
  return <C {...p} />;
}
const ShortcutsDialog = lazy(() => import("./components/ShortcutsDialog").then((m) => ({ default: m.ShortcutsDialog })));
const Onboarding = lazy(() => import("./components/Onboarding").then((m) => ({ default: m.Onboarding })));
const WhatsNew = lazy(() => import("./components/WhatsNew").then((m) => ({ default: m.WhatsNew })));
const autoDialogs = () => import("./components/AutoConfigDialogs");
const EnableAutoDialog = lazy(() => autoDialogs().then((m) => ({ default: m.EnableAutoDialog })));
const DisableAutoDialog = lazy(() => autoDialogs().then((m) => ({ default: m.DisableAutoDialog })));
const RestoreDialog = lazy(() => autoDialogs().then((m) => ({ default: m.RestoreDialog })));
/** Cada diálogo diferido con su propio límite: si uno tarda, no oculta al que ya está abierto, y
 *  si falla (al cargar su fragmento o al pintarse) se cierra él solo con un aviso, en lugar de
 *  que la pantalla de error sustituya a toda la ventana. */
const Deferred = ({ children, onFail }: { children: ReactNode; onFail: (e: unknown) => void }) => (
  <DialogBoundary onFail={onFail}>
    <Suspense fallback={null}>{children}</Suspense>
  </DialogBoundary>
);

// Iconos de la barra: elementos fijos, no se vuelven a crear en cada render de App.
const ICON_ARRANGE = <IconArrange />;
const ICON_UNDO = <IconUndo />;
const ICON_CODE = <IconCode />;
const ICON_REFRESH = <IconRefresh />;
const ICON_KEYBOARD = <IconKeyboard />;
const ICON_SETTINGS = <IconSettings />;
const ICON_AUTO = <IconAuto />;

/** Aviso breve (se va solo) o error (se queda hasta cerrarlo o hasta que se resuelve). */
type Notice = { msg: string; action?: { label: string; title?: string; run: () => void } };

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
  // entra desde ese lado. `quick`: cambio muy seguido al anterior, el panel aparece sin más.
  const [dir, setDir] = useState<1 | -1 | 0>(0);
  const [quick, setQuick] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [toast, setToast] = useState<Notice | null>(null); // se va solo
  const [toastOut, setToastOut] = useState(false); // saliendo: se funde antes de desmontarse
  const [failure, setFailure] = useState<string | null>(null); // error: se queda hasta cerrarlo
  const applyFailure = useRef<string | null>(null); // el último error de aplicar (ver apply)
  // Regiones vivas siempre montadas (solo para lectores de pantalla): una región que aparece ya
  // con su texto no siempre se anuncia. Cada mensaje es un nodo nuevo (`n`), aunque se repita.
  const [polite, setPolite] = useState({ n: 0, text: "" });
  const [assertive, setAssertive] = useState({ n: 0, text: "" });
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
  const [whatsNew, setWhatsNew] = useState<{ entries: ChangelogEntry[]; all: ChangelogEntry[] } | null>(null);
  const whatsNewChecked = useRef(false);
  const refreshSys = useCallback(() => {
    // Por la caché compartida: Ajustes y la tarjeta de la tapa ven lo mismo sin volver a pedirlo.
    sysInfoCache.get({ fresh: true }).then(setSysInfo).catch(() => {});
  }, []);

  const say = useCallback(
    (text: string, urgent = false) => (urgent ? setAssertive : setPolite)((l) => ({ n: l.n + 1, text })),
    [],
  );
  /** Aviso visible y anunciado. Los errores no caducan: se quedan hasta cerrarlos o hasta que
   *  se resuelven (p. ej. al aplicar bien después de un fallo). */
  const flash = useCallback(
    (msg: string, kind: "ok" | "error" = "ok", opts?: { action?: Notice["action"]; say?: string }) => {
      if (kind === "error") setFailure(msg);
      else {
        setToast({ msg, action: opts?.action });
        setToastOut(false);
      }
      say(opts?.say ?? msg, kind === "error");
    },
    [say],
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
      // Sin Hyprland ya lo explica su pantalla; un aviso fijo seguiría ahí cuando vuelva.
      if (isNoHyprland(msg)) setError(msg);
      else flash(msg, "error");
    },
    [flash],
  );
  /** Un diálogo diferido no se pudo cargar o pintar: se cierra y se dice, el resto sigue. */
  const dialogFailed = (e: unknown, close: () => void) => {
    close();
    flash(`No se pudo abrir esta ventana (${e instanceof Error ? e.message : String(e)}). Si se repite, cierra y vuelve a abrir Display00.`, "error");
  };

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
      sysInfoCache.get({ fresh: true }).catch((e: unknown) => {
        console.error("Display00: no se pudo leer la información del sistema", e);
        return null;
      }),
      settingsCache.get({ fresh: true }).catch(() => null),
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
      // Como aviso de error persistente: load() borra `error` al releer las pantallas.
      if (e.payload) flash(`Error al revertir: ${e.payload}. Revisa tus pantallas.`, "error");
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

  // El aviso breve se va solo: primero sale (150 ms, ver .toast.out) y luego se desmonta.
  useEffect(() => {
    if (!toast) return;
    const t = setTimeout(() => setToastOut(true), toast.action ? 6000 : 3500);
    return () => clearTimeout(t);
  }, [toast]);
  useEffect(() => {
    if (!toastOut) return;
    const t = setTimeout(() => setToast(null), 150);
    return () => clearTimeout(t);
  }, [toastOut]);

  const current = useMemo(() => monitors.find((m) => m.id === selected) ?? null, [monitors, selected]);
  // El panel solo usa de las demás pantallas el nombre, si están activas y a quién duplican:
  // con esta lista estable no se vuelve a pintar cuando otra se mueve o cambia el foco.
  const panelSig = monitors.map((m) => [m.id, m.name, friendlyName(m), m.disabled, m.mirror ?? ""].join("\u0000")).join("\u0001");
  const panelMonitors = useMemo(() => monitors, [panelSig]); // eslint-disable-line react-hooks/exhaustive-deps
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
    if (toast?.action) setToastOut(true); // su «Deshacer» ya no corresponde a lo que se ve
  };

  const discard = () => {
    // Se puede deshacer (Ctrl+Z) por si Esc se pulsó sin querer: se avisa y se ofrece.
    history.current.last = 0;
    checkpoint();
    const snap = monitorsRef.current;
    setMonitors(originalRef.current);
    setFitKey((k) => k + 1);
    // «Deshacer» recupera justo lo descartado, aunque después haya habido otros cambios.
    const restore = () => {
      const cur = monitorsRef.current;
      if (snap.length !== cur.length || snap.some((m, i) => m.id !== cur[i].id)) {
        flash("No se pudieron recuperar los cambios: se conectó o desconectó una pantalla", "error");
        return;
      }
      const h = history.current;
      if (h.stack[h.stack.length - 1] === snap) h.stack.pop();
      setCanUndo(h.stack.length > 0);
      setMonitors(snap);
    };
    flash("Cambios descartados", "ok", {
      action: { label: "Deshacer", title: "Deshacer (Ctrl+Z)", run: restore },
      say: "Cambios descartados. Ctrl+Z los recupera.",
    });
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
  const lastPick = useRef(-Infinity);
  const choose = useCallback((id: number) => {
    if (selectedRef.current === id) return;
    // Varios cambios seguidos (clics rápidos en las pestañas): la entrada del panel se
    // reiniciaría en cada uno y quedaría casi transparente. Solo se anima el primero.
    const now = performance.now();
    setQuick(now - lastPick.current < 350);
    lastPick.current = now;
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
      applyFailure.current = p;
      flash(p, "error");
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const { revertIn } = await applyMonitors(list);
      setPending(revertIn);
      // El error de un intento anterior ya está resuelto; otros avisos (la toma de control,
      // los ajustes ilegibles…) siguen hasta que se cierren.
      const prev = applyFailure.current;
      applyFailure.current = null;
      setFailure((f) => (f !== null && f === prev ? null : f));
    } catch (e) {
      applyFailure.current = String(e);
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
  // Novedades tras actualizar: una sola vez por arranque, sin solaparse con otros modales. El
  // historial se carga solo si hay una versión sin ver.
  useEffect(() => {
    if (!sysInfo || whatsNewChecked.current) return;
    if (sysInfo.firstRun) {
      whatsNewChecked.current = true;
      markSeen(localStorage, VERSION);
      return;
    }
    if (modalOpen) return;
    whatsNewChecked.current = true;
    if (!hasUnseenVersion(localStorage, VERSION)) return;
    loadChangelog().then(
      (all) => {
        const entries = whatsNewToShow(localStorage, all, VERSION, false);
        if (entries.length > 0) setWhatsNew({ entries, all });
      },
      // Sin historial no hay novedades que enseñar; se verán en Ajustes › Acerca de.
      (e: unknown) => console.error("Display00: no se pudo leer el historial de cambios", e),
    );
  }, [sysInfo, modalOpen]);

  /** Flechas: mueven la pantalla seleccionada; al dejar de pulsar se recoloca y se anuncia. */
  const nudge = (dx: number, dy: number) => {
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
      say(`Posición ${p.x}, ${p.y}`);
    }, 600);
  };

  // Atajos de teclado. Evento de efecto: lee siempre el estado del último render sin volver a
  // suscribirse (antes, un ref reasignado en cada render).
  const onKey = useEffectEvent((e: KeyboardEvent) => {
    // Un menú o diálogo ya atendió la tecla (p. ej. ↑/↓ en el menú de tema).
    if (modalOpen || e.defaultPrevented) return;
    const el = e.target as HTMLElement;
    const typing = /^(INPUT|SELECT|TEXTAREA)$/.test(el.tagName);
    const mod = e.ctrlKey || e.metaKey;
    if (mod && (e.key === "Enter" || e.key.toLowerCase() === "s")) {
      e.preventDefault();
      if (dirty && !busy && !problem) void apply();
    } else if (mod && e.key.toLowerCase() === "z" && !typing) {
      e.preventDefault();
      undo();
    } else if (e.key === "Escape" && !typing) {
      if (dirty && !busy) discard();
    } else if (e.key.startsWith("Arrow") && arrowsMoveMonitor(el) && !mod && !e.altKey) {
      const d = e.shiftKey ? 100 : 10;
      const v = { ArrowLeft: [-d, 0], ArrowRight: [d, 0], ArrowUp: [0, -d], ArrowDown: [0, d] }[e.key];
      if (v) {
        e.preventDefault();
        nudge(v[0], v[1]);
      }
    }
  });
  useEffect(() => {
    const h = (e: KeyboardEvent) => onKey(e);
    window.addEventListener("keydown", h);
    return () => window.removeEventListener("keydown", h);
  }, []);

  useEffect(() => () => clearTimeout(nudgeTimer.current), []);

  // Con la ventana ya pintada y en reposo, se cargan Ajustes y el menú de tema (unos 20 kB): la
  // primera vez que se abran aparecen al momento, también sin pasar antes por su botón.
  useEffect(() => {
    if (!loaded) return;
    const t = setTimeout(() => {
      void loadSettings();
      void loadThemeMenu();
    }, 2000);
    return () => clearTimeout(t);
  }, [loaded]);

  // El aviso de error de lectura también se anuncia (ya no lleva role="alert" propio).
  useEffect(() => {
    if (error) say(error, true);
  }, [error, say]);
  // Barra de cambios: se anuncia al aparecer y cuando cambia su mensaje (p. ej. un problema).
  const pendingMsg = dirty || busy ? (problem ?? "Tienes cambios sin aplicar") : null;
  useEffect(() => {
    if (pendingMsg) say(pendingMsg);
  }, [pendingMsg, say]);
  const twins = useMemo(() => duplicateLabels(monitors.map(friendlyName)), [monitors]);
  const themeName = theme === "system" ? "Sistema" : (getTheme(theme)?.name ?? theme);
  const preloadSettings = () => {
    void loadSettings();
  };
  const preloadThemeMenu = () => void loadThemeMenu();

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
    <div className={`app${pendingMsg ? " has-bar" : ""}${failure ? " has-alert" : ""}`}>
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
          {monitors.map((m) => {
            const name = friendlyName(m);
            // Dos pantallas con el mismo nombre (gemelas sin n.º de serie, portátil de doble
            // pantalla): el conector las distingue en el texto, el title y el nombre accesible.
            const twin = twins.has(name);
            return (
              <button
                key={m.id}
                className={`tab ${m.id === selected ? "active" : ""} ${m.disabled ? "off" : ""}`}
                onClick={() => choose(m.id)}
                title={`${m.description || name} · ${m.name}${m.disabled ? " (desactivada)" : ""}`}
                aria-label={`${name}${twin ? ` ${m.name}` : ""}${m.disabled ? ", desactivada" : ""}`}
                aria-current={m.id === selected ? "true" : undefined}
              >
                {isInternal(m) ? <IconLaptop /> : <IconMonitor />}
                <span className="tab-name">{name}</span>
                {twin && <span className="tab-port">{m.name}</span>}
              </button>
            );
          })}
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
            // El nombre empieza por el texto visible (WCAG 2.5.3); sin texto, en ventana estrecha.
            aria-label={autoOn === null ? "Autoconfiguración" : `Autoconfiguración ${autoOn ? "activada" : "desactivada"}`}
          >
            {ICON_AUTO}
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
          {/* Solo icono: `data-tip` muestra el nombre también con el foco de teclado (el title
              solo sale al pasar el ratón). */}
          <button
            className="icon"
            onClick={organize}
            disabled={monitors.length < 2}
            title="Organizar: colocar las pantallas activas una junto a otra"
            aria-label="Organizar pantallas"
            data-tip="Organizar pantallas"
          >
            {ICON_ARRANGE}
          </button>
          <button
            className="icon"
            onClick={undo}
            disabled={!canUndo}
            title="Deshacer (Ctrl+Z)"
            aria-label="Deshacer"
            data-tip="Deshacer · Ctrl+Z"
          >
            {ICON_UNDO}
          </button>
          <span className="sep" />
          <button
            className="icon"
            onClick={showPreview}
            title="Ver la configuración generada"
            aria-label="Ver la configuración generada"
            data-tip="Ver la configuración generada"
          >
            {ICON_CODE}
          </button>
          <button
            className="icon"
            onClick={load}
            title="Volver a leer las pantallas"
            aria-label="Volver a leer las pantallas"
            data-tip="Volver a leer las pantallas"
          >
            {ICON_REFRESH}
          </button>
          <span className="sep" />
          <button
            className="icon"
            onClick={() => setShowKeys(true)}
            title="Atajos de teclado"
            aria-label="Atajos de teclado"
            data-tip="Atajos de teclado"
          >
            {ICON_KEYBOARD}
          </button>
          <button
            ref={themeBtn}
            className="icon"
            onClick={() => setThemeMenu((v) => !v)}
            onPointerEnter={preloadThemeMenu}
            onFocus={preloadThemeMenu}
            title={`Tema: ${themeName}`}
            aria-label="Cambiar tema"
            aria-haspopup="menu"
            aria-expanded={themeMenu}
            data-tip={`Tema: ${themeName}`}
          >
            {theme === "system" ? ICON_AUTO : getTheme(theme)?.scheme === "light" ? <IconSun /> : <IconMoon />}
          </button>
          <button
            className="icon"
            onClick={() => {
              setSettingsSection(undefined);
              setShowSettings(true);
            }}
            onPointerEnter={preloadSettings}
            onFocus={preloadSettings}
            title="Ajustes"
            aria-label="Ajustes"
            data-tip="Ajustes"
          >
            {ICON_SETTINGS}
          </button>
        </div>
      </header>

      {/* Sin role="alert": lo anuncia la región viva de abajo (siempre montada). */}
      {error && (
        <div className="error">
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
        <main className="content" data-dir={dir} data-quick={quick ? "" : undefined}>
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
              monitors={panelMonitors}
              lidAvailable={sysInfo?.lidAvailable !== false}
              onChange={onPanelChange}
            />
          )}
        </main>
      )}

      {pendingMsg && (
        <div className="action-bar" role="region" aria-label="Cambios sin aplicar">
          <span className={problem ? "warn" : undefined}>{pendingMsg}</span>
          <button onClick={discard} disabled={busy} title="Descartar (Esc)">
            Descartar
          </button>
          <button className="primary" disabled={busy || !!problem} onClick={() => apply()} title="Aplicar (Ctrl+Intro)">
            {busy ? "Aplicando…" : "Aplicar cambios"}
          </button>
        </div>
      )}

      {/* Avisos visibles: el error se queda hasta cerrarlo; el resto se va solo. Los anuncia
          la región viva, no ellos (aparecen ya con su texto). */}
      {(failure || toast) && (
        <div className="toasts">
          {failure && (
            <div className="toast error">
              <span>{failure}</span>
              <button className="ghost toast-close" onClick={() => setFailure(null)} aria-label="Cerrar aviso" title="Cerrar aviso">
                ✕
              </button>
            </div>
          )}
          {toast && (
            <div className={`toast${toastOut ? " out" : ""}`} onClick={() => setToastOut(true)}>
              <span>{toast.msg}</span>
              {toast.action && (
                <button
                  className="toast-action"
                  title={toast.action.title}
                  onClick={(e) => {
                    e.stopPropagation();
                    toast.action!.run();
                    setToastOut(true);
                  }}
                >
                  {toast.action.label}
                </button>
              )}
            </div>
          )}
        </div>
      )}

      <div className="sr-only" role="status" aria-live="polite">
        {polite.text && <span key={polite.n}>{polite.text}</span>}
      </div>
      <div className="sr-only" role="alert">
        {assertive.text && <span key={assertive.n}>{assertive.text}</span>}
      </div>

      {whatsNew && (
        <Deferred onFail={(e) => dialogFailed(e, () => setWhatsNew(null))}>
          <WhatsNew
            mode="update"
            entries={whatsNew.entries}
            all={whatsNew.all}
            onClose={() => {
              markSeen(localStorage, VERSION);
              setWhatsNew(null);
            }}
          />
        </Deferred>
      )}

      {themeMenu && (
        <Deferred onFail={(e) => dialogFailed(e, () => setThemeMenu(false))}>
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
        </Deferred>
      )}

      {showKeys && (
        <Deferred onFail={(e) => dialogFailed(e, () => setShowKeys(false))}>
          <ShortcutsDialog onClose={() => setShowKeys(false)} />
        </Deferred>
      )}

      {showSettings && (
        <Deferred onFail={(e) => dialogFailed(e, () => setShowSettings(false))}>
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
            loadChangelog={loadChangelog}
          />
        </Deferred>
      )}

      {autoDlg === "enable" && (
        <Deferred onFail={(e) => dialogFailed(e, () => setAutoDlg(null))}>
          <EnableAutoDialog
            onClose={() => setAutoDlg(null)}
            onConfirm={async () => {
              const plan = await doTakeover();
              setAutoDlg(null);
              await applyPlan(plan);
            }}
          />
        </Deferred>
      )}
      {autoDlg === "disable" && (
        <Deferred onFail={(e) => dialogFailed(e, () => setAutoDlg(null))}>
          <DisableAutoDialog onClose={() => setAutoDlg(null)} onDisable={disableOnly} onRestore={restore} />
        </Deferred>
      )}
      {autoDlg === "restore" && (
        <Deferred onFail={(e) => dialogFailed(e, () => setAutoDlg(null))}>
          <RestoreDialog onClose={() => setAutoDlg(null)} onConfirm={restore} />
        </Deferred>
      )}

      {showOnboarding && sysInfo && (
        <Deferred onFail={(e) => dialogFailed(e, () => setOnboarded(true))}>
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
        </Deferred>
      )}

      {/* La confirmación de 15 s no se difiere: es la red de seguridad si la imagen falla. */}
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
