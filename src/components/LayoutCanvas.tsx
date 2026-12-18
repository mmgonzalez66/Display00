import { type CSSProperties, memo, useCallback, useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from "react";
import { fitView, selectsTile } from "../lib/keys";
import { hasMode } from "../lib/layout";
import { type Rect, settle, snapMove } from "../lib/snap";
import { isInternal, logicalSize, type Monitor } from "../lib/types";
import { friendlyName } from "./MonitorPanel";

interface Props {
  monitors: Monitor[];
  fitKey: number;
  /** Se está moviendo la seleccionada con las flechas: sin deslizamiento (clase `kbd`). */
  nudging?: boolean;
  onRetry: () => void;
  selected: number | null;
  onSelect: (id: number) => void;
  onMove: (id: number, x: number, y: number) => void;
}

/** Distancia de enganche en píxeles de PANTALLA (independiente del zoom del lienzo). */
const SNAP_PX = 24;
const PADDING = 48;
const ROT = ["", "↻ 90°", "↻ 180°", "↻ 270°"];

const RESIZE_SETTLE_MS = 150;
/** La tarjeta de un espejo va detrás de su origen, asomando abajo a la derecha como una carta
 *  de debajo: el origen queda entero a la vista y se puede pulsar y arrastrar. Cuánto asoma
 *  depende del tamaño de la tarjeta; con sitio, en la franja de abajo va su nombre. */
const mirrorOffset = (w: number, h: number) => Math.round(Math.min(22, Math.max(10, Math.min(w, h) * 0.18)));
const MIRROR_LABEL_MIN = 16;

/** Texto de la tarjeta bajo el nombre: modo, estado o a quién duplica. */
const tileInfo = (m: Monitor, source: Monitor | undefined) =>
  m.disabled
    ? "Desactivada"
    : source
      ? `Duplica ${friendlyName(source)}`
      : hasMode(m)
        ? `${m.width} × ${m.height}, ${Math.round(m.refreshRate)} Hz`
        : "Detectando modo…";

const place = (x: number, y: number) => `translate3d(${x}px, ${y}px, 0)`;

/** Actualiza el texto de la posición sin pasar por React (conserva su nodo de texto). */
const setLabel = (tile: HTMLElement | undefined, x: number, y: number) => {
  const t = tile?.querySelector(".monitor-pos")?.firstChild;
  if (t) t.nodeValue = `${x}, ${y}`;
};

interface View {
  k: number;
  ox: number;
  oy: number;
}

interface DragState {
  id: number;
  dx: number;
  dy: number;
  moved: boolean;
  rect: DOMRect;
  size: { w: number; h: number };
  pending: { cx: number; cy: number; ctrl: boolean } | null;
  last: { x: number; y: number };
  free: boolean;
  raf: number;
}

interface TileProps {
  m: Monitor;
  source: Monitor | undefined;
  tx: number;
  ty: number;
  w: number;
  h: number;
  /** Espejo: cuánto asoma por debajo de su origen o del espejo que tiene delante (px). */
  off: number;
  selected: boolean;
  /** La que entra en el orden de Tab (la seleccionada, o la primera sin selección). */
  tabbable: boolean;
  dragging: boolean;
  /** Espejo de la pantalla arrastrada: la sigue sin transición. */
  following: boolean;
  onSelect: (id: number) => void;
  onDown: (e: React.PointerEvent<HTMLDivElement>, m: Monitor, source: Monitor | undefined) => void;
  register: (id: number, el: HTMLDivElement | null) => void;
}

/** Una pantalla del lienzo. Memoizada: solo se repinta si cambia algo suyo. */
const Tile = memo(function Tile({ m, source, tx, ty, w, h, off, selected, tabbable, dragging, following, onSelect, onDown, register }: TileProps) {
  const posId = useId();
  const name = friendlyName(m);
  const info = tileInfo(m, source);
  return (
    <div
      ref={(el) => register(m.id, el)}
      className={[
        "monitor",
        selected && "selected",
        dragging && "dragging",
        following && "following",
        m.disabled && "disabled",
        m.focused && "focused",
        source && "mirror",
        isInternal(m) && "internal",
      ]
        .filter(Boolean)
        .join(" ")}
      style={{ transform: place(tx, ty), width: w, height: h, ...(source ? { "--off": `${off}px` } : null) } as CSSProperties}
      // Solo la seleccionada entra en el orden de Tab: así el siguiente Tab llega a su panel
      // (antes cada tarjeta se seleccionaba al enfocarla y el panel quedaba inalcanzable).
      // Las demás se eligen con clic o con las pestañas de arriba.
      tabIndex={tabbable ? 0 : -1}
      role="button"
      aria-pressed={selected}
      // En el orden del texto visible (conector, nombre, modo); la posición, como descripción.
      aria-label={`${m.name}, ${name}, ${info}`}
      aria-describedby={source ? undefined : posId}
      // Con el nombre recortado o sin texto (tarjeta pequeña), al pasar el ratón.
      title={`${name} (${m.name}) · ${info}`}
      onKeyDown={(e) => {
        if (selectsTile(e)) {
          e.preventDefault();
          onSelect(m.id);
        }
      }}
      onPointerDown={(e) => onDown(e, m, source)}
    >
      {source ? (
        // Del espejo solo se ve la franja que asoma bajo su origen: ahí, su nombre.
        <div className="monitor-screen">
          {off >= MIRROR_LABEL_MIN && (
            <span className="mirror-label" aria-hidden="true">
              {m.name} · duplica
            </span>
          )}
        </div>
      ) : (
        <div className="monitor-screen">
          <span className="monitor-port">
            {m.name}
            {m.transform % 4 !== 0 && <i className="monitor-rot">{ROT[m.transform % 4]}</i>}
          </span>
          <span className="monitor-name">{name}</span>
          <span className="monitor-info">
            {m.disabled || !hasMode(m) ? (
              <span>{info}</span>
            ) : (
              <>
                <span>
                  {m.width} × {m.height}
                </span>
                <span>{Math.round(m.refreshRate)} Hz</span>
              </>
            )}
          </span>
          <span className="monitor-pos">
            {`${m.x}, ${m.y}`}
          </span>
          <span id={posId} className="sr-only">
            Posición {m.x}, {m.y}
          </span>
        </div>
      )}
    </div>
  );
});

export const LayoutCanvas = memo(function LayoutCanvas({
  monitors,
  fitKey,
  nudging = false,
  onRetry,
  selected,
  onSelect,
  onMove,
}: Props) {
  const ref = useRef<HTMLDivElement>(null);
  const [box, setBox] = useState({ w: 800, h: 500 });
  const drag = useRef<DragState | null>(null);
  const [dragId, setDragId] = useState<number | null>(null);
  const [free, setFree] = useState(false); // Ctrl pulsado durante el arrastre
  // Los deslizamientos se activan tras la primera medida real (el cuadro inicial es provisional)
  // y se suspenden mientras se redimensiona la ventana.
  const [ready, setReady] = useState(false);
  const [resizing, setResizing] = useState(false);
  const nodes = useRef(new Map<number, HTMLDivElement>());
  const guideX = useRef<HTMLDivElement>(null);
  const guideY = useRef<HTMLDivElement>(null);

  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    let raf = 0;
    let timer = 0;
    let first = true;
    // Primera medida antes de pintar: con el cuadro provisional, las pantallas se pintarían en
    // un sitio y saltarían al siguiente fotograma, cuando responde el ResizeObserver.
    let w = el.clientWidth;
    let h = el.clientHeight;
    setBox({ w, h });
    const ro = new ResizeObserver(([e]) => {
      const nw = e.contentRect.width;
      const nh = e.contentRect.height;
      const wasFirst = first;
      if (first) {
        first = false;
        raf = requestAnimationFrame(() => setReady(true));
      }
      if (Math.abs(nw - w) < 1 && Math.abs(nh - h) < 1) return;
      w = nw;
      h = nh;
      setBox({ w: nw, h: nh });
      if (!wasFirst) {
        setResizing(true);
        clearTimeout(timer);
        timer = window.setTimeout(() => setResizing(false), RESIZE_SETTLE_MS);
      }
    });
    ro.observe(el);
    return () => {
      ro.disconnect();
      cancelAnimationFrame(raf);
      clearTimeout(timer);
    };
  }, []);

  const sizeSig = monitors
    .map((m) => {
      const { w, h } = logicalSize(m);
      return `${m.id}:${w}x${h}`;
    })
    .join();

  // Encuadre: calcula escala y desplazamiento para que todo quepa en el lienzo.
  const fitted: View = useMemo(() => {
    return fitView(
      monitors.map((m) => ({ x: m.x, y: m.y, ...logicalSize(m) })),
      box,
      PADDING,
    );
    // El encuadre solo se recalcula al cambiar el tamaño de la ventana, de las pantallas
    // o `fitKey` (organizar, recargar), para que la vista no "salte" mientras se arrastra.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [box, sizeSig, fitKey]);
  // Durante un arrastre se conserva el encuadre aunque cambien las pantallas (una conectada en
  // ese momento): reencuadrar movería la tarjeta bajo el puntero. Se aplica al soltar.
  const held = useRef(fitted);
  if (dragId === null) held.current = fitted;
  const view = held.current;

  // Cuánto asoma cada espejo bajo su origen (`step`) y a qué distancia queda (`total`). Si hay
  // varios del mismo origen, se escalonan: el último en el DOM (pintado encima de los otros)
  // va más cerca, y así cada uno deja ver su franja.
  const offsets = new Map<number, { step: number; total: number }>();
  monitors.forEach((m, i) => {
    if (!m.mirror) return;
    const src = monitors.find((o) => o.name === m.mirror);
    if (!src) return;
    const { w, h } = logicalSize(src);
    const step = mirrorOffset(w * view.k, h * view.k);
    const after = monitors.filter((o, j) => j > i && o.mirror === m.mirror).length;
    offsets.set(m.id, { step, total: step * (after + 1) });
  });

  // Los manejadores del arrastre (estables) leen siempre el último estado desde aquí.
  const latest = useRef({ monitors, view, offsets, onMove });
  latest.current = { monitors, view, offsets, onMove };

  // Al desmontar a mitad de arrastre: no dejar un frame pendiente.
  useEffect(
    () => () => {
      const d = drag.current;
      drag.current = null;
      if (d) cancelAnimationFrame(d.raf);
    },
    [],
  );

  const register = useCallback((id: number, el: HTMLDivElement | null) => {
    if (el) nodes.current.set(id, el);
    else nodes.current.delete(id);
  }, []);

  /** Escribe la posición (en coordenadas de layout) de una pantalla y de sus espejos. */
  const writePos = (id: number, x: number, y: number) => {
    const { monitors: ms, view: v, offsets: offs } = latest.current;
    const me = ms.find((m) => m.id === id);
    if (!me) return;
    const n = nodes.current.get(id);
    if (n) n.style.transform = place(v.ox + x * v.k, v.oy + y * v.k);
    for (const o of ms) {
      if (o.mirror !== me.name) continue;
      const mn = nodes.current.get(o.id);
      const off = offs.get(o.id)?.total ?? 0;
      if (mn) mn.style.transform = place(v.ox + x * v.k + off, v.oy + y * v.k + off);
    }
  };

  /** Referencias del imán: las demás pantallas activas, sin espejos. Del estado más reciente:
   *  si se conecta una pantalla a mitad de arrastre, también cuenta (antes se congelaban). */
  const othersOf = (id: number): Rect[] =>
    latest.current.monitors
      .filter((o) => o.id !== id && !o.mirror && !o.disabled)
      .map((o) => ({ x: o.x, y: o.y, ...logicalSize(o) }));

  // Si React vuelve a pintar a mitad de arrastre (llega `monitors-changed`), la tarjeta sigue
  // donde la lleva el puntero y no donde dice el estado, que solo cambia al soltar.
  useLayoutEffect(() => {
    const d = drag.current;
    if (d?.moved) writePos(d.id, d.last.x, d.last.y);
  });

  /** Marca la tarjeta arrastrada y sus espejos (sin transición mientras siguen al puntero).
   *  Directamente en el DOM para que valga desde el primer frame, sin esperar al commit. */
  const markDrag = (id: number, on: boolean) => {
    const { monitors: ms } = latest.current;
    nodes.current.get(id)?.classList.toggle("dragging", on);
    const me = ms.find((m) => m.id === id);
    if (!me) return;
    for (const o of ms) if (o.mirror === me.name) nodes.current.get(o.id)?.classList.toggle("following", on);
  };

  const showGuides = (gx: number | null, gy: number | null) => {
    const { view: v } = latest.current;
    const ex = guideX.current;
    const ey = guideY.current;
    if (ex) {
      ex.style.display = gx === null ? "none" : "block";
      if (gx !== null) ex.style.transform = `translate3d(${v.ox + gx * v.k}px, 0, 0)`;
    }
    if (ey) {
      ey.style.display = gy === null ? "none" : "block";
      if (gy !== null) ey.style.transform = `translate3d(0, ${v.oy + gy * v.k}px, 0)`;
    }
  };

  const setFreeFlag = (d: DragState, f: boolean) => {
    if (d.free === f) return;
    d.free = f;
    setFree(f);
  };

  /** Calcula (con imán) la posición del puntero pendiente y la aplica directamente al DOM. */
  const step = (d: DragState) => {
    const p = d.pending;
    if (!p) return;
    d.pending = null;
    const { view: v } = latest.current;
    const x = Math.round((p.cx - d.rect.left - v.ox) / v.k - d.dx);
    const y = Math.round((p.cy - d.rect.top - v.oy) / v.k - d.dy);
    setFreeFlag(d, p.ctrl);
    let fx = x;
    let fy = y;
    let gx: number | null = null;
    let gy: number | null = null;
    if (!p.ctrl) {
      const s = snapMove({ x, y, ...d.size }, othersOf(d.id), SNAP_PX / v.k);
      fx = s.x;
      fy = s.y;
      for (const g of s.guides) {
        if (g.axis === "x") gx = g.at;
        else gy = g.at;
      }
    }
    showGuides(gx, gy);
    d.last = { x: fx, y: fy };
    writePos(d.id, fx, fy);
    setLabel(nodes.current.get(d.id), fx, fy);
  };

  const finish = (e: React.PointerEvent, cancel: boolean) => {
    const d = drag.current;
    drag.current = null;
    if (!d) return;
    cancelAnimationFrame(d.raf);
    // Primero el último movimiento pendiente (puede volver a mostrar guías o el modo libre)…
    if (!cancel && d.moved) step(d);
    // …y después la limpieza.
    showGuides(null, null);
    setFreeFlag(d, false);
    const { monitors: ms, onMove: move } = latest.current;
    const me = ms.find((m) => m.id === d.id);
    const node = nodes.current.get(d.id);
    markDrag(d.id, false); // antes de colocar: así la tarjeta (y sus espejos) se deslizan a su sitio
    setDragId(null);
    if (!me) return;
    let final = { x: me.x, y: me.y };
    if (!cancel && d.moved) {
      // Al soltar: nunca dejarla suelta ni encima de otra (salvo movimiento libre con Ctrl).
      final = e.ctrlKey ? d.last : settle({ x: d.last.x, y: d.last.y, ...d.size }, othersOf(d.id));
    }
    // El DOM debe quedar igual que lo que React pintará tras el commit.
    writePos(me.id, final.x, final.y);
    setLabel(node, final.x, final.y);
    if (final.x !== me.x || final.y !== me.y) move(me.id, final.x, final.y);
  };

  const onDown = useCallback(
    (e: React.PointerEvent<HTMLDivElement>, m: Monitor, source: Monitor | undefined) => {
      const tile = e.currentTarget;
      const canvas = tile.parentElement!;
      canvas.setPointerCapture(e.pointerId);
      onSelect(m.id);
      if (e.button !== 0 || source || m.disabled) return; // espejos y desactivadas no se arrastran
      const { monitors: ms, view: v } = latest.current;
      const rect = canvas.getBoundingClientRect();
      // Se agarra donde se ve: a mitad de una recolocación (se desliza al soltar o al ajustar)
      // la posición visual no es aún la del estado. Se fija ahí, y la de sus espejos, para que
      // no siga deslizándose bajo el puntero ni salte al empezar a moverla.
      const at = new DOMMatrixReadOnly(getComputedStyle(tile).transform);
      const vx = (at.m41 - v.ox) / v.k;
      const vy = (at.m42 - v.oy) / v.k;
      tile.style.transform = place(at.m41, at.m42);
      for (const o of ms) {
        if (o.mirror !== m.name) continue;
        const mn = nodes.current.get(o.id);
        if (mn) {
          const mt = new DOMMatrixReadOnly(getComputedStyle(mn).transform);
          mn.style.transform = place(mt.m41, mt.m42);
        }
      }
      drag.current = {
        id: m.id,
        dx: (e.clientX - rect.left - v.ox) / v.k - vx,
        dy: (e.clientY - rect.top - v.oy) / v.k - vy,
        moved: false,
        rect,
        size: logicalSize(m),
        pending: null,
        last: { x: Math.round(vx), y: Math.round(vy) },
        free: false,
        raf: 0,
      };
    },
    [onSelect],
  );

  const hasSelected = monitors.some((m) => m.id === selected);
  return (
    <div
      ref={ref}
      className={`canvas${ready && !resizing ? " animate" : ""}${nudging ? " kbd" : ""}`}
      onPointerMove={(e) => {
        const d = drag.current;
        if (!d) return;
        if (!d.moved) {
          d.moved = true;
          markDrag(d.id, true);
          setDragId(d.id);
        }
        d.pending = { cx: e.clientX, cy: e.clientY, ctrl: e.ctrlKey };
        if (!d.raf) {
          d.raf = requestAnimationFrame(() => {
            d.raf = 0;
            step(d);
          });
        }
      }}
      onPointerUp={(e) => finish(e, false)}
      onPointerCancel={(e) => finish(e, true)}
      // Captura perdida sin pointerup (p. ej. la ventana pierde el puntero): soltar donde está.
      // Tras un pointerup normal también llega, pero el arrastre ya está cerrado (no hace nada).
      onLostPointerCapture={(e) => finish(e, false)}
    >
      <div className="canvas-grid" />
      {monitors.length === 0 ? (
        <div className="canvas-empty">
          <p>No se detecta ninguna pantalla. Comprueba que Hyprland está en marcha y vuelve a buscar.</p>
          <button onClick={onRetry} style={{ pointerEvents: "auto" }}>
            Volver a buscar
          </button>
        </div>
      ) : (
        <p className="canvas-hint">
          {free ? (
            <>Movimiento libre: suelta para colocar</>
          ) : (
            <>
              Arrastra las pantallas para colocarlas; se alinean solas. Mantén <kbd>Ctrl</kbd> para
              moverlas libremente y usa las flechas para afinar.
            </>
          )}
        </p>
      )}
      <div ref={guideX} className="guide guide-x" />
      <div ref={guideY} className="guide guide-y" />
      {monitors.map((m, i) => {
        // Un espejo se dibuja detrás de su origen, asomando, y no se puede arrastrar.
        const source = m.mirror ? monitors.find((o) => o.name === m.mirror) : undefined;
        const base = source ?? m;
        const { w, h } = logicalSize(base);
        const off = source ? offsets.get(m.id) : undefined;
        const offset = off?.total ?? 0;
        return (
          <Tile
            key={m.id}
            m={m}
            source={source}
            tx={view.ox + base.x * view.k + offset}
            ty={view.oy + base.y * view.k + offset}
            w={w * view.k}
            h={h * view.k}
            off={off?.step ?? 0}
            selected={m.id === selected}
            tabbable={hasSelected ? m.id === selected : i === 0}
            dragging={m.id === dragId}
            following={!!source && source.id === dragId}
            onSelect={onSelect}
            onDown={onDown}
            register={register}
          />
        );
      })}
    </div>
  );
});
