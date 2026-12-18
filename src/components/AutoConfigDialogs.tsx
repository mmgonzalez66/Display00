import { useEffect, useState } from "react";
import { scanConflicts } from "../lib/api";
import { groupConflicts, lineRange } from "../lib/conflicts";
import type { Conflict } from "../lib/types";
import { useDialog } from "../lib/useDialog";
import "./dialogs.css";

const errText = (e: unknown) => String(e).replace(/^Error:\s*/, "");

/** Lista de reglas previas agrupadas por archivo, con el texto en monoespaciado. */
export function ConflictList({ conflicts }: { conflicts: Conflict[] }) {
  const groups = groupConflicts(conflicts);
  const long = conflicts.length > 4;
  return (
    <div className="cf-groups">
      {groups.map((g) => (
        <details key={g.file} className="cf-group" open={!long}>
          <summary>
            {/* rtl solo para que el corte quede al principio; la ruta se lee de izquierda a derecha
                (sin <bdi>, la «/» inicial se pintaba al final). */}
            <span className="cf-file" title={g.file}>
              <bdi dir="ltr">{g.file}</bdi>
            </span>
            <span className="dlg-count">
              {g.items.length} {g.items.length === 1 ? "regla" : "reglas"}
            </span>
          </summary>
          <ul>
            {g.items.map((c, i) => (
              <li key={i}>
                <span className="cf-line">L{lineRange(c)}</span>
                <pre>{c.text}</pre>
              </li>
            ))}
          </ul>
        </details>
      ))}
    </div>
  );
}

interface EnableProps {
  /** Hace el takeover y lo que sigue; rechaza con el mensaje si falla. */
  onConfirm: () => Promise<void>;
  onClose: () => void;
}

export function EnableAutoDialog({ onConfirm, onClose }: EnableProps) {
  const [conflicts, setConflicts] = useState<Conflict[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const ref = useDialog<HTMLDivElement>(() => !busy && onClose());

  useEffect(() => {
    scanConflicts().then(setConflicts).catch((e) => {
      setConflicts([]);
      setError(errText(e));
    });
  }, []);

  const go = async () => {
    setBusy(true);
    setError(null);
    try {
      await onConfirm();
      onClose();
    } catch (e) {
      setError(errText(e));
      setBusy(false);
    }
  };

  return (
    // Anclado arriba: la lista de reglas llega después y, centrado, el diálogo se recolocaría.
    <div className="dlg-backdrop stack top" onClick={() => !busy && onClose()}>
      <div
        ref={ref}
        className="dlg dlg-lg"
        role="dialog"
        aria-modal="true"
        aria-labelledby="auto-title"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="dlg-head">
          <div>
            <h2 id="auto-title">Display00 se encargará de las pantallas</h2>
            <p>Display00 gestionará la disposición, resolución y posición de tus monitores.</p>
          </div>
        </div>
        <div className="dlg-body">
          {conflicts === null ? (
            <p className="dlg-note">Buscando reglas anteriores…</p>
          ) : conflicts.length === 0 ? (
            <p className="dlg-note">No hay reglas de monitores anteriores que desactivar.</p>
          ) : (
            <section className="dlg-section">
              <div className="dlg-section-head">
                <h3>Se desactivarán (no se borran)</h3>
                <span className="dlg-count">{conflicts.length}</span>
              </div>
              <p className="dlg-note">
                Estas reglas se comentarán para que no choquen con Display00:
              </p>
              <ConflictList conflicts={conflicts} />
            </section>
          )}
          <p className="dlg-note">
            Antes de tocar nada se crean copias de seguridad de cada archivo. Puedes deshacerlo
            cuando quieras con <strong>Restaurar configuración anterior</strong>.
          </p>
          {error && <p className="dlg-error" role="alert">{error}</p>}
        </div>
        <div className="dlg-foot">
          <span className="dlg-hint"><kbd>Esc</kbd> para cancelar</span>
          <span className="spacer" />
          <button onClick={onClose} disabled={busy}>Cancelar</button>
          <button className="primary" onClick={go} disabled={busy || conflicts === null}>
            {busy ? "Activando…" : "Activar autoconfiguración"}
          </button>
        </div>
      </div>
    </div>
  );
}

interface DisableProps {
  onDisable: () => Promise<void>;
  onRestore: () => Promise<void>;
  onClose: () => void;
}

export function DisableAutoDialog({ onDisable, onRestore, onClose }: DisableProps) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const ref = useDialog<HTMLDivElement>(() => !busy && onClose());

  const run = async (fn: () => Promise<void>) => {
    setBusy(true);
    setError(null);
    try {
      await fn();
      onClose();
    } catch (e) {
      setError(errText(e));
      setBusy(false);
    }
  };

  return (
    <div className="dlg-backdrop stack" onClick={() => !busy && onClose()}>
      <div
        ref={ref}
        className="dlg dlg-md"
        role="dialog"
        aria-modal="true"
        aria-labelledby="off-title"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="dlg-head">
          <div>
            <h2 id="off-title">Desactivar la autoconfiguración</h2>
            <p>Display00 dejará de gestionar las pantallas automáticamente.</p>
          </div>
        </div>
        <div className="dlg-body">
          <div className="opt-list">
            <button className="opt" disabled={busy} onClick={() => run(onDisable)}>
              <strong>Solo desactivar</strong>
              <small>Las reglas anteriores siguen comentadas; no se toca ningún archivo.</small>
            </button>
            <button className="opt" disabled={busy} onClick={() => run(onRestore)}>
              <strong>Desactivar y restaurar mi configuración anterior</strong>
              <small>Se reactivan las reglas que Display00 había comentado.</small>
            </button>
          </div>
          {error && <p className="dlg-error" role="alert">{error}</p>}
        </div>
        <div className="dlg-foot">
          <span className="dlg-hint"><kbd>Esc</kbd> para cancelar</span>
          <span className="spacer" />
          <button onClick={onClose} disabled={busy}>Cancelar</button>
        </div>
      </div>
    </div>
  );
}

interface RestoreProps {
  onConfirm: () => Promise<void>;
  onClose: () => void;
}

export function RestoreDialog({ onConfirm, onClose }: RestoreProps) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const ref = useDialog<HTMLDivElement>(() => !busy && onClose());
  const go = async () => {
    setBusy(true);
    setError(null);
    try {
      await onConfirm();
      onClose();
    } catch (e) {
      setError(errText(e));
      setBusy(false);
    }
  };
  return (
    <div className="dlg-backdrop stack" onClick={() => !busy && onClose()}>
      <div
        ref={ref}
        className="dlg dlg-sm"
        role="alertdialog"
        aria-modal="true"
        aria-labelledby="rst-title"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="dlg-body">
          <h2 id="rst-title" className="dlg-title">
            Restaurar configuración anterior
          </h2>
          <p className="dlg-note">
            Se reactivarán las reglas de monitores que Display00 comentó al activar la
            autoconfiguración, y esta se desactivará.
          </p>
          {error && <p className="dlg-error" role="alert">{error}</p>}
        </div>
        <div className="dlg-foot">
          <span className="spacer" />
          <button onClick={onClose} disabled={busy}>Cancelar</button>
          <button className="primary" onClick={go} disabled={busy}>
            {busy ? "Restaurando…" : "Restaurar"}
          </button>
        </div>
      </div>
    </div>
  );
}
