import { memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { fitView, selectsTile } from "../lib/keys";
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

const MIRROR_OFFSET = 14;
const RESIZE_SETTLE_MS = 150;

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
  others: Rect[];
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
const Tile = memo(function Tile({ m, source, tx, ty, w, h, selected, tabbable, dragging, following, onSelect, onDown, register }: TileProps) {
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
      style={{ transform: place(tx, ty), width: w, height: h }}
      // Solo la seleccionada entra en el orden de Tab: así el siguiente Tab llega a su panel
      // (antes cada tarjeta se seleccionaba al enfocarla y el panel quedaba inalcanzable).
      // Las demás se eligen con clic o con las pestañas de arriba.
      tabIndex={tabbable ? 0 : -1}
      role="button"
      aria-pressed={selected}
      aria-label={`${friendlyName(m)}, ${m.name}${m.disabled ? ", desactivada" : ""}`}
      onKeyDown={(e) => {
        if (selectsTile(e)) {
          e.preventDefault();
          onSelect(m.id);
        }
      }}
      onPointerDown={(e) => onDown(e, m, source)}
    >
      <div className="monitor-screen">
        <span className="monitor-port">
          {m.name}
          {m.transform % 4 !== 0 && <i className="monitor-rot">{ROT[m.transform % 4]}</i>}
        </span>
        <span className="monitor-name">{friendlyName(m)}</span>
        <span className="monitor-info">
          {m.disabled ? (
            <span>Desactivada</span>
          ) : source ? (
            <span>Duplica {friendlyName(source)}</span>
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
      </div>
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
  const view: View = useMemo(() => {
    return fitView(
      monitors.map((m) => ({ x: m.x, y: m.y, ...logicalSize(m) })),
      box,
      PADDING,
    );
    // El encuadre solo se recalcula al cambiar el tamaño de la ventana, de las pantallas
    // o `fitKey` (organizar, recargar), para que la vista no "salte" mientras se arrastra.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [box, sizeSig, fitKey]);

  // Los manejadores del arrastre (estables) leen siempre el último estado desde aquí.
  const latest = useRef({ monitors, view, onMove });
  latest.current = { monitors, view, onMove };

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
    const { monitors: ms, view: v } = latest.current;
    const me = ms.find((m) => m.id === id);
    if (!me) return;
    const n = nodes.current.get(id);
    if (n) n.style.transform = place(v.ox + x * v.k, v.oy + y * v.k);
    for (const o of ms) {
      if (o.mirror !== me.name) continue;
      const mn = nodes.current.get(o.id);
      if (mn)
        mn.style.transform = place(v.ox + x * v.k + MIRROR_OFFSET, v.oy + y * v.k + MIRROR_OFFSET);
    }
  };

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
      const s = snapMove({ x, y, ...d.size }, d.others, SNAP_PX / v.k);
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
      final = e.ctrlKey ? d.last : settle({ x: d.last.x, y: d.last.y, ...d.size }, d.others);
    }
    // El DOM debe quedar igual que lo que React pintará tras el commit.
    writePos(me.id, final.x, final.y);
    setLabel(node, final.x, final.y);
    if (final.x !== me.x || final.y !== me.y) move(me.id, final.x, final.y);
  };

  const onDown = useCallback(
    (e: React.PointerEvent<HTMLDivElement>, m: Monitor, source: Monitor | undefined) => {
      const canvas = e.currentTarget.parentElement!;
      canvas.setPointerCapture(e.pointerId);
      onSelect(m.id);
      if (e.button !== 0 || source || m.disabled) return; // espejos y desactivadas no se arrastran
      const { monitors: ms, view: v } = latest.current;
      const rect = canvas.getBoundingClientRect();
      drag.current = {
        id: m.id,
        dx: (e.clientX - rect.left - v.ox) / v.k - m.x,
        dy: (e.clientY - rect.top - v.oy) / v.k - m.y,
        moved: false,
        rect,
        // Referencias para el imán: todas las demás pantallas salvo los espejos.
        others: ms
          .filter((o) => o.id !== m.id && !o.mirror && !o.disabled)
          .map((o) => ({ x: o.x, y: o.y, ...logicalSize(o) })),
        size: logicalSize(m),
        pending: null,
        last: { x: m.x, y: m.y },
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
        // Un espejo se dibuja sobre su origen, desplazado, y no se puede arrastrar.
        const source = m.mirror ? monitors.find((o) => o.name === m.mirror) : undefined;
        const base = source ?? m;
        const { w, h } = logicalSize(base);
        const offset = source ? MIRROR_OFFSET : 0;
        return (
          <Tile
            key={m.id}
            m={m}
            source={source}
            tx={view.ox + base.x * view.k + offset}
            ty={view.oy + base.y * view.k + offset}
            w={w * view.k}
            h={h * view.k}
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
