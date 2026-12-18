import { useEffect, useRef, useState } from "react";
import { confirmKeyAction } from "../lib/keys";
import { useDialog } from "../lib/useDialog";
import "./dialogs.css";

/** Registra --p como número para poder animarla (WebKitGTK 2.40+). Sin soporte, la cuenta atrás va a saltos. */
const smoothRing = (() => {
  try {
    CSS.registerProperty({ name: "--p", syntax: "<number>", inherits: false, initialValue: "1" });
    return true;
  } catch {
    return typeof CSS !== "undefined" && typeof CSS.registerProperty === "function"; // ya registrada
  }
})();

interface Props {
  seconds: number;
  onKeep: () => void;
  onRevert: () => void;
}

/** "¿Mantener estos cambios?" con cuenta atrás. La reversión automática real la hace el
 *  backend (funciona aunque no se vea la pantalla); esta cuenta atrás solo la muestra.
 *  Teclado: Intro mantiene, Esc revierte. */
export function ConfirmDialog({ seconds, onKeep, onRevert }: Props) {
  const [left, setLeft] = useState(seconds);

  useEffect(() => {
    const t = setInterval(() => setLeft((l) => Math.max(0, l - 1)), 1000);
    return () => clearInterval(t);
  }, []);

  const done = useRef(false); // una sola decisión, aunque se pulse varias veces
  const decide = useRef({ onKeep, onRevert });
  decide.current = { onKeep, onRevert };
  // En la pila de diálogos: si aparece sobre otro (Ajustes), Esc revierte aquí en lugar de
  // cerrar el de abajo, y Tab no se escapa a controles ocultos.
  const ref = useDialog<HTMLDivElement>(() => {
    if (done.current) return;
    done.current = true;
    decide.current.onRevert();
  });
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const a = confirmKeyAction(e.key, (e.target as HTMLElement | null)?.tagName ?? "", e.repeat);
      if (!a || done.current) return;
      e.preventDefault();
      done.current = true;
      if (a === "keep") decide.current.onKeep();
      else decide.current.onRevert();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  // Para el lector de pantalla: el plazo se lee con la descripción al abrir y se recuerda a
  // los 10 y a los 5 s (no cada segundo: el texto de la región solo cambia dos veces).
  const mark = left <= 5 ? 5 : left <= 10 ? 10 : null;

  return (
    <div className="dlg-backdrop">
      <div
        className="dlg cfm"
        ref={ref}
        role="alertdialog"
        aria-modal="true"
        aria-labelledby="cfm-title"
        aria-describedby="cfm-desc"
      >
        <div className="cfm-body">
          <div
            className={`cfm-ring ${left <= 5 ? "urgent" : ""} ${smoothRing ? "smooth" : ""}`}
            style={{ "--p": left / seconds, animationDuration: `${seconds}s` } as React.CSSProperties}
            aria-hidden="true"
          >
            <span>{left}</span>
          </div>
          <div>
            <h2 id="cfm-title">¿Mantener esta configuración?</h2>
            <p id="cfm-desc">
              Si no confirmas, se volverá a la configuración anterior en{" "}
              <strong>{left} s</strong>. Si te has quedado sin imagen, no hagas nada.
            </p>
          </div>
        </div>
        <p className="sr-only" role="status">
          {mark && `Quedan ${mark} segundos para volver a la configuración anterior.`}
        </p>
        <div className="dlg-foot">
          <span className="dlg-hint">
            <kbd>Intro</kbd> mantener · <kbd>Esc</kbd> revertir
          </span>
          <span className="spacer" />
          <button onClick={() => !done.current && ((done.current = true), onRevert())}>Revertir</button>
          <button className="primary" autoFocus onClick={() => !done.current && ((done.current = true), onKeep())}>
            Mantener cambios
          </button>
        </div>
      </div>
    </div>
  );
}
