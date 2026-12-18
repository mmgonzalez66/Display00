import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import "@fontsource-variable/plus-jakarta-sans";
import "@fontsource/m-plus-rounded-1c/latin-800.css";
import { trackInputMode } from "./lib/inputMode";
import { applyTheme, storedTheme } from "./lib/theme";
import { applyUiStyle, storedUiStyle } from "./lib/uiStyle";
import "./styles/theme.css";
import "./styles/themes.css";
import "./styles/vision.css";
import "./styles/anime.css";

// Antes del primer render, para que no haya un destello del otro tema.
applyTheme(storedTheme());
applyUiStyle(storedUiStyle());
// Teclado o puntero: con el teclado, seleccionar y cambiar de apartado no se anima (html.kbd-nav).
trackInputMode();

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);

// Quita las transiciones del arranque (evita el fundido desde el tema por defecto).
requestAnimationFrame(() => requestAnimationFrame(() => document.documentElement.classList.remove("boot")));
