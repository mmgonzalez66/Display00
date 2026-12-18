import { type RefObject, useLayoutEffect, useRef } from "react";
import { keyboardDriven } from "./inputMode.ts";

/**
 * Indicador deslizante de un grupo de pestañas: coloca un elemento (la "pastilla") bajo la
 * pestaña activa y, al cambiar de pestaña, lo desliza hasta la nueva.
 *
 * Escribe directamente en el DOM, sin renders de React. Solo se anima `transform` (FLIP: el
 * tamaño final se fija en seco y la pastilla parte, escalada, de donde se ve ahora): así lo
 * compone la GPU. Animar `width` obligaría a WebKitGTK a recalcular en el hilo principal cada
 * fotograma, a la mitad de fotogramas por segundo.
 *
 * El contenedor debe ser el `offsetParent` de las pestañas (position: relative) y la pastilla
 * llevar `transform-origin: 0 0`. Solo se anima el cambio de pestaña (clase `ready` con la
 * transición) hecho con el puntero; la primera colocación, los reajustes por tamaño (ventana,
 * fuentes, tema) y los cambios con el teclado (`kbd-nav`, ver inputMode.ts) son inmediatos.
 *
 * Además marca el contenedor con `overflowing` cuando las pestañas no caben: el CSS solo lo
 * hace desplazable entonces, porque dentro de un contenedor con scroll WebKitGTK tampoco
 * anima la pastilla en la GPU.
 *
 * @param active  identificador de la pestaña activa (vuelve a colocar al cambiar)
 * @param layout  cualquier valor que cambie cuando cambian las pestañas (alta, baja, nombre)
 */
export function useSlidingIndicator<T extends HTMLElement>(
  container: RefObject<HTMLElement | null>,
  active: unknown,
  layout: unknown = null,
  selector = '[aria-selected="true"], .active',
) {
  const ind = useRef<T>(null);
  const last = useRef("");
  useLayoutEffect(() => {
    const box = container.current;
    const el = ind.current;
    if (!box || !el) return;
    const place = (animate: boolean) => {
      box.classList.toggle(
        "overflowing",
        box.scrollWidth > box.clientWidth + 1 || box.scrollHeight > box.clientHeight + 1,
      );
      const t = box.querySelector<HTMLElement>(selector);
      if (!t) {
        el.style.opacity = "0";
        last.current = "";
        return;
      }
      const x = t.offsetLeft;
      const y = t.offsetTop;
      const w = t.offsetWidth;
      const h = t.offsetHeight;
      const sig = `${x},${y},${w},${h}`;
      if (sig === last.current) return;
      const moving = animate && last.current !== "" && w > 0 && h > 0;
      last.current = sig;
      el.style.opacity = "";
      if (!moving) {
        el.classList.remove("ready");
        el.style.width = `${w}px`;
        el.style.height = `${h}px`;
        el.style.transform = `translate(${x}px, ${y}px)`;
        return;
      }
      // Punto de partida: lo que se ve ahora (también a mitad de un deslizamiento anterior).
      const from = el.getBoundingClientRect();
      const b = box.getBoundingClientRect();
      const fx = from.left - b.left - box.clientLeft + box.scrollLeft;
      const fy = from.top - b.top - box.clientTop + box.scrollTop;
      el.classList.remove("ready");
      el.style.width = `${w}px`;
      el.style.height = `${h}px`;
      el.style.transform = `translate(${fx}px, ${fy}px) scale(${from.width / w}, ${from.height / h})`;
      void el.offsetWidth; // fija el punto de partida antes de activar la transición
      el.classList.add("ready");
      el.style.transform = `translate(${x}px, ${y}px)`;
    };
    place(!keyboardDriven());
    const ro = new ResizeObserver(() => place(false));
    ro.observe(box);
    for (const c of box.children) if (c !== el) ro.observe(c);
    return () => ro.disconnect();
  }, [container, active, layout, selector]);
  return ind;
}
