import { useDialog } from "../lib/useDialog";
import "./dialogs.css";

const KEYS: [string[], string][] = [
  [["←", "↑", "→", "↓"], "Mover la pantalla seleccionada (10 px)"],
  [["Mayús", "←↑→↓"], "Mover en pasos de 100 px"],
  [["Ctrl", "Arrastrar"], "Mover sin imán"],
  [["Ctrl", "Intro"], "Aplicar cambios (también Ctrl+S)"],
  [["Esc"], "Descartar cambios"],
  [["Ctrl", "Z"], "Deshacer"],
  [["Tab"], "Cambiar entre pantallas y controles"],
];

export function ShortcutsDialog({ onClose }: { onClose: () => void }) {
  const ref = useDialog<HTMLDivElement>(onClose);

  return (
    <div className="dlg-backdrop" onClick={onClose}>
      <div
        ref={ref}
        className="dlg"
        role="dialog"
        aria-modal="true"
        aria-labelledby="keys-title"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="dlg-body keys-body">
          <div>
            <h2 id="keys-title">Atajos de teclado</h2>
            <ul className="keys">
              {KEYS.map(([keys, text]) => (
                <li key={text}>
                  <span>
                    {keys.map((k) => (
                      <kbd key={k}>{k}</kbd>
                    ))}
                  </span>
                  <span>{text}</span>
                </li>
              ))}
            </ul>
          </div>
        </div>
        <div className="dlg-foot">
          <span className="spacer" />
          <button className="primary" autoFocus onClick={onClose}>
            Cerrar
          </button>
        </div>
      </div>
    </div>
  );
}
