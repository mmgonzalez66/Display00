import React from "react";
import ReactDOM from "react-dom/client";
// CSS de diálogos que se cargan en diferido (React.lazy): aquí, antes que App.css y los estilos,
// para que la cascada sea la de siempre. Si llegaran con su fragmento, irían detrás de anime.css
// y le ganarían con la misma especificidad.
import "./components/themepicker.css";
import "./components/whatsnew.css";
import App from "./App";
import { ErrorBoundary } from "./components/ErrorBoundary";
import "@fontsource-variable/plus-jakarta-sans";
import "@fontsource-variable/geist";
import "@fontsource-variable/geist-mono";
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
    {/* Un fallo de render mostraría una ventana en blanco: mejor una pantalla de error útil. */}
    <ErrorBoundary>
      <App />
    </ErrorBoundary>
  </React.StrictMode>,
);

// Quita las transiciones del arranque (evita el fundido desde el tema por defecto).
requestAnimationFrame(() => requestAnimationFrame(() => document.documentElement.classList.remove("boot")));
