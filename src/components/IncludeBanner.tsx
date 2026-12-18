import { useState } from "react";
import { addInclude } from "../lib/api";
import type { SystemInfo } from "../lib/types";
import "./dialogs.css";

interface Props {
  info: SystemInfo;
  onDone: () => void;
  onDismiss: () => void;
  onToast: (msg: string, kind?: "ok" | "error") => void;
}

/** Aviso cuando Hyprland no carga el archivo de monitores de Display00. */
export function IncludeBanner({ info, onDone, onDismiss, onToast }: Props) {
  const inc = info.include;
  const [busy, setBusy] = useState(false);
  const [copied, setCopied] = useState(false);

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(inc.line);
      setCopied(true);
      setTimeout(() => setCopied(false), 2000);
    } catch {
      onToast("No se pudo copiar; selecciona el texto manualmente", "error");
    }
  };

  const add = async () => {
    setBusy(true);
    try {
      await addInclude();
      onToast("Listo: Hyprland cargará los monitores de Display00");
      onDone();
    } catch (e) {
      onToast(String(e), "error");
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="include-banner" role="region" aria-label="Configuración de Hyprland">
      <div className="include-main">
        <strong>
          Hyprland no está cargando el archivo de monitores de Display00, así que los cambios
          no se conservarán al reiniciar.
        </strong>
        <p>
          Archivo: <code>{inc.file}</code>
        </p>
        {inc.writable ? (
          <p>
            Añade esta línea a <code>{inc.main}</code>:
          </p>
        ) : (
          <p>
            Tu configuración es de solo lectura (p. ej. gestionada por Nix / Home Manager) y no se puede editar
            desde aquí. Añade esta línea en tu configuración de Nix, por ejemplo en{" "}
            <code>wayland.windowManager.hyprland.extraConfig</code>:
          </p>
        )}
        <div className="include-line">
          <code>{inc.line}</code>
          {/* Sin aria-label fijo: ocultaba el «Copiado». El aviso va aparte, en una región viva. */}
          <button onClick={copy}>{copied ? "Copiado" : "Copiar"}</button>
          <span className="sr-only" role="status">
            {copied ? "Línea copiada" : ""}
          </span>
        </div>
      </div>
      <div className="include-actions">
        {inc.writable && (
          <button className="primary" onClick={add} disabled={busy}>
            {busy ? "Añadiendo…" : "Añadirlo automáticamente"}
          </button>
        )}
        <button className="ghost" onClick={onDismiss} aria-label="Ocultar aviso">
          ✕
        </button>
      </div>
    </div>
  );
}
