/** Estilo de interfaz: "vision" (tarjetas de cristal flotantes), "anime" (fondos pintados en la paleta de cada tema, que también muestran las pantallas) o "clasico" (diseño original). */
import { useEffect, useRef, useState } from "react";
import { fadeThemeChange } from "./motion.ts";

export type UiStyle = "vision" | "anime" | "clasico";
export interface UiStyleDef { id: UiStyle; name: string; description: string }

export const UI_STYLES: readonly UiStyleDef[] = [
  { id: "vision", name: "Vision", description: "Paneles de cristal flotantes sobre fondo azul noche." },
  { id: "anime", name: "Anime", description: "Fondos pintados como los de una película de animación, en la paleta de cada tema." },
  { id: "clasico", name: "Clásico", description: "El diseño original, plano y compacto." },
];

export const DEFAULT_UI_STYLE: UiStyle = "vision";
export const UI_STYLE_KEY = "display00.uiStyle";
const EVENT = "display00-uistyle";

export function normalizeUiStyle(v: unknown): UiStyle {
  if (typeof v !== "string") return DEFAULT_UI_STYLE;
  const s = v.trim().toLowerCase();
  if (s === "vision" || s === "anime") return s;
  if (s === "clasico" || s === "clásico" || s === "classic") return "clasico";
  return DEFAULT_UI_STYLE;
}

export function storedUiStyle(): UiStyle {
  try {
    return normalizeUiStyle(localStorage.getItem(UI_STYLE_KEY));
  } catch {
    return DEFAULT_UI_STYLE;
  }
}

export function applyUiStyle(s: UiStyle): void {
  document.documentElement.dataset.ui = s;
}

export function useUiStyle(): [UiStyle, (s: UiStyle) => void] {
  const [style, setStyle] = useState<UiStyle>(storedUiStyle);
  const booted = useRef(false);

  useEffect(() => {
    // El primer pase lo pinta main.tsx; solo los cambios del usuario se funden.
    if (!booted.current || document.documentElement.dataset.ui === style) applyUiStyle(style);
    else fadeThemeChange(() => applyUiStyle(style));
    booted.current = true;
  }, [style]);

  // Sincroniza entre instancias del hook. El valor viaja en el evento (no se relee de
  // localStorage): sin almacenamiento, releerlo devolvería el valor por defecto y desharía el cambio.
  useEffect(() => {
    const sync = (e: Event) => setStyle(normalizeUiStyle((e as CustomEvent<unknown>).detail));
    window.addEventListener(EVENT, sync);
    return () => window.removeEventListener(EVENT, sync);
  }, []);

  const set = (s: UiStyle) => {
    try {
      localStorage.setItem(UI_STYLE_KEY, s);
    } catch {
      /* sin almacenamiento: solo en memoria */
    }
    setStyle(s);
    window.dispatchEvent(new CustomEvent(EVENT, { detail: s }));
  };

  return [style, set];
}
