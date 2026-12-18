import type { KeyboardEvent } from "react";

/** Acción del diálogo "¿Mantener esta configuración?" para una tecla.
 *  Intro sobre un botón enfocado lo activa el propio botón (si no, "Revertir" con foco
 *  ejecutaría también "Mantener"); las repeticiones al mantener pulsada se ignoran. */
export function confirmKeyAction(key: string, targetTag: string, repeat: boolean): "keep" | "revert" | null {
  if (repeat) return null;
  if (key === "Escape") return "revert";
  if (key === "Enter" && targetTag !== "BUTTON") return "keep";
  return null;
}

/** Ajuste del encuadre del lienzo: escala y desplazamiento finitos aunque los datos no lo sean
 *  (pantallas sin tamaño aún, lienzo sin medir). */
export function fitView(
  rects: { x: number; y: number; w: number; h: number }[],
  box: { w: number; h: number },
  padding: number,
): { k: number; ox: number; oy: number } {
  const fallback = { k: 0.1, ox: 0, oy: 0 };
  if (rects.length === 0) return fallback;
  const minX = Math.min(...rects.map((r) => r.x));
  const minY = Math.min(...rects.map((r) => r.y));
  const maxX = Math.max(...rects.map((r) => r.x + r.w));
  const maxY = Math.max(...rects.map((r) => r.y + r.h));
  // margen extra para poder arrastrar
  const spanW = (maxX - minX) * 1.4;
  const spanH = (maxY - minY) * 1.4;
  const k = Math.min((box.w - padding * 2) / spanW, (box.h - padding * 2) / spanH);
  if (!Number.isFinite(k) || k <= 0) return fallback;
  return {
    k,
    ox: (box.w - (maxX - minX) * k) / 2 - minX * k,
    oy: (box.h - (maxY - minY) * k) / 2 - minY * k,
  };
}

/** Lo que hace falta de un elemento para decidir a dónde van las flechas. */
export interface FocusTarget {
  tagName: string;
  closest(selector: string): unknown;
}

/** ¿Deben las flechas mover la pantalla seleccionada? */
export function arrowsMoveMonitor(el: FocusTarget | null): boolean {
  if (!el || el.tagName === "BODY" || el.tagName === "HTML") return true;
  if (/^(INPUT|SELECT|TEXTAREA)$/.test(el.tagName)) return false;
  // Otros controles (botones, radios, pestañas, «Información del monitor»…) usan las
  // flechas a su manera o no las usan: moverían la pantalla sin querer.
  return el.closest(".monitor, .canvas") != null;
}

/** Índice de la opción a la que llevan las flechas (o Inicio/Fin) en un grupo de radios. */
export function radioStep(key: string, index: number, count: number, enabled?: boolean[]): number | null {
  const ok = (i: number) => enabled?.[i] !== false;
  const walk = (from: number, dir: 1 | -1) => {
    for (let n = 1; n < count; n++) {
      const i = (((from + dir * n) % count) + count) % count;
      if (ok(i)) return i;
    }
    return null;
  };
  let next: number | null;
  switch (key) {
    case "ArrowRight":
    case "ArrowDown":
      next = walk(index, 1);
      break;
    case "ArrowLeft":
    case "ArrowUp":
      next = walk(index, -1);
      break;
    case "Home":
      next = ok(0) ? 0 : walk(0, 1);
      break;
    case "End":
      next = ok(count - 1) ? count - 1 : walk(count - 1, -1);
      break;
    default:
      return null;
  }
  return next === index ? null : next;
}

/** Flechas, Inicio y Fin en un grupo de radios (`role="radiogroup"`): elige la opción y le
 *  pasa el foco, como un grupo de radios nativo. `enabled[i]` dice si se puede elegir. */
export function onRadioKey(
  e: KeyboardEvent<HTMLElement>,
  index: number,
  enabled: boolean[],
  select: (i: number) => void,
) {
  const next = radioStep(e.key, index, enabled.length, enabled);
  if (next === null) return;
  e.preventDefault();
  select(next);
  e.currentTarget.querySelectorAll<HTMLElement>('[role="radio"]')[next]?.focus();
}

/** ¿Elige esta tecla la tarjeta enfocada? Solo Intro o Espacio sin modificadores: con Ctrl,
 *  Intro es «Aplicar» (atajo global) y no debe quedarse en la tarjeta. */
export function selectsTile(e: { key: string; ctrlKey: boolean; metaKey: boolean; altKey: boolean }): boolean {
  return (e.key === "Enter" || e.key === " ") && !e.ctrlKey && !e.metaKey && !e.altKey;
}
