import { memo, type ReactNode, useId, useMemo, useState } from "react";
import { enablePatch, hasMode, isValidScale, nearestValidScale, parseCoord, parseModes, validScales } from "../lib/layout";
import { onRadioKey } from "../lib/keys";
import { isInternal, logicalSize, type Monitor } from "../lib/types";
import { LidCard } from "./LidCard";

interface Props {
  monitor: Monitor;
  original?: Monitor;
  monitors: Monitor[];
  /** Hay tapa (App ya lo sabe por system_info): sin ella no se monta la tarjeta de la tapa. */
  lidAvailable?: boolean;
  onChange: (patch: Partial<Monitor>) => void;
}

/** Elemento fijo: el panel se vuelve a pintar con cada flecha o arrastre, y la tarjeta de la
 *  tapa (sin props) no tiene por qué repetir su render con él. */
const LID_CARD = <LidCard />;

const TRANSFORMS = [
  "Normal",
  "90°",
  "180°",
  "270°",
  "Volteado",
  "Volteado 90°",
  "Volteado 180°",
  "Volteado 270°",
];

const resKey = (w: number, h: number) => `${w}x${h}`;

/** Nombre legible: "AOC 25G3ZM" en vez de "HDMI-A-1". */
export function friendlyName(m: Monitor) {
  if (isInternal(m)) return "Pantalla del portátil";
  const name = [m.make, m.model].filter(Boolean).join(" ").trim();
  return name || m.name;
}

/** Campo con etiqueta y marca de "modificado" (el punto, y el texto para lectores de pantalla). */
function Field({ label, changed, children }: { label: string; changed?: boolean; children: ReactNode }) {
  return (
    <label className={`field ${changed ? "changed" : ""}`}>
      <span>
        {label}
        {changed && <span className="sr-only"> (modificado)</span>}
      </span>
      {children}
    </label>
  );
}

/** Entero con borrador local mientras se escribe: no propaga texto inválido, lo explica con un
 *  mensaje (fuera de la etiqueta, para que no entre en el nombre del campo) y, sin borrador,
 *  muestra siempre el valor actual (sin un efecto que lo copie y repita el render). */
function CoordInput({ value, onCommit, label, changed }: { value: number; onCommit: (n: number) => void; label: string; changed?: boolean }) {
  const [draft, setDraft] = useState<string | null>(null);
  const text = draft ?? String(value);
  const invalid = parseCoord(text) === null;
  const errId = useId();
  return (
    <div className="coord">
      <Field label={label} changed={changed}>
        <input
          type="text"
          inputMode="numeric"
          className={invalid ? "invalid" : ""}
          aria-invalid={invalid}
          aria-describedby={invalid ? errId : undefined}
          value={text}
          onChange={(e) => {
            setDraft(e.target.value);
            const n = parseCoord(e.target.value);
            if (n !== null) onCommit(n);
          }}
          onBlur={() => setDraft(null)}
        />
      </Field>
      {/* Siempre montado (región viva): así se anuncia al aparecer el texto. */}
      <small id={errId} className="field-error" aria-live="polite">
        {invalid ? `Escribe un número entero: al salir vuelve a ${value}` : ""}
      </small>
    </div>
  );
}

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="panel-section">
      <h3 className="section-title">{title}</h3>
      {children}
    </section>
  );
}

function Switch({
  label,
  hint,
  checked,
  disabled,
  onChange,
}: {
  label: string;
  hint?: string;
  checked: boolean;
  disabled?: boolean;
  onChange: (v: boolean) => void;
}) {
  return (
    <label className="toggle">
      <span className="toggle-text">
        <strong>{label}</strong>
        {hint && <small>{hint}</small>}
      </span>
      <input type="checkbox" checked={checked} disabled={disabled} onChange={(e) => onChange(e.target.checked)} />
      <span className="toggle-track" />
    </label>
  );
}

/** Selector Extender / Duplicar. Solo en pantallas externas: duplicar la del portátil
 *  dejaría el sistema sin una pantalla propia que controlar. */
function DisplayMode({ m, orig, monitors, onChange }: { m: Monitor; orig?: Monitor } & Omit<Props, "monitor" | "original">) {
  // Orígenes válidos: otras pantallas activas que no son a su vez un espejo.
  const sources = monitors
    .filter((o) => o.name !== m.name && !o.disabled && !o.mirror)
    .sort((a, b) => Number(isInternal(b)) - Number(isInternal(a)));
  const mirroredBy = monitors.filter((o) => o.mirror === m.name);
  const canMirror = sources.length > 0 && mirroredBy.length === 0;
  const source = monitors.find((o) => o.name === m.mirror);

  return (
    <Section title="Modo de visualización">
      <div
        className="segmented"
        role="radiogroup"
        aria-label="Modo de visualización"
        style={{ "--seg-n": 2, "--seg-i": m.mirror ? 1 : 0 } as React.CSSProperties}
        onKeyDown={(e) =>
          onRadioKey(e, m.mirror ? 1 : 0, [true, canMirror || !!m.mirror], (i) =>
            onChange({ mirror: i === 0 ? null : (sources[0]?.name ?? null) }),
          )
        }
      >
        <button
          type="button"
          role="radio"
          aria-checked={!m.mirror}
          tabIndex={m.mirror ? -1 : 0}
          className={!m.mirror ? "active" : ""}
          onClick={() => onChange({ mirror: null })}
        >
          Extender
        </button>
        <button
          type="button"
          role="radio"
          aria-checked={!!m.mirror}
          tabIndex={m.mirror ? 0 : -1}
          className={m.mirror ? "active" : ""}
          disabled={!canMirror && !m.mirror}
          onClick={() => !m.mirror && onChange({ mirror: sources[0]?.name ?? null })}
        >
          Duplicar
        </button>
      </div>

      {m.mirror ? (
        <Field label="Mostrar lo mismo que" changed={!!orig && orig.mirror !== m.mirror}>
          <select value={m.mirror} onChange={(e) => onChange({ mirror: e.target.value })}>
            {source && !sources.includes(source) && (
              <option value={source.name}>{friendlyName(source)} ({source.name})</option>
            )}
            {sources.map((o) => (
              <option key={o.name} value={o.name}>
                {friendlyName(o)} ({o.name})
              </option>
            ))}
          </select>
        </Field>
      ) : (
        <p className="hint">
          {mirroredBy.length > 0
            ? `No se puede duplicar: ${mirroredBy.map(friendlyName).join(", ")} ya duplica esta pantalla.`
            : sources.length === 0
              ? "No hay otra pantalla activa que duplicar."
              : "Esta pantalla amplía el escritorio. Elige Duplicar para que muestre lo mismo que otra."}
        </p>
      )}
    </Section>
  );
}

export const MonitorPanel = memo(function MonitorPanel({ monitor: m, original: o, monitors, lidAvailable = true, onChange }: Props) {
  // Desactivar la última pantalla activa dejaría el sistema sin imagen.
  const lastActive = !m.disabled && !monitors.some((x) => x.id !== m.id && !x.disabled);
  // Recién conectada, Hyprland la lista un instante sin modo (0x0): no hay nada que elegir.
  const detecting = !hasMode(m);
  // La lista de modos solo cambia con la pantalla: no se vuelve a leer con cada flecha.
  const parsed = useMemo(() => parseModes(m.availableModes), [m.availableModes]);
  const modes = parsed.some((md) => md.width === m.width && md.height === m.height)
    ? parsed
    : [{ width: m.width, height: m.height, refreshRate: m.refreshRate }, ...parsed];

  // Resoluciones únicas, de mayor a menor.
  const resolutions = [...new Map(modes.map((md) => [resKey(md.width, md.height), md])).values()]
    .sort((a, b) => b.width * b.height - a.width * a.height);

  // Tasas de refresco para la resolución actual, de mayor a menor. Las casi iguales
  // (120 / 119,98 / 119,88) son una sola opción: el núcleo elige la variante "de PC"
  // por HDMI para que no cambie el rango de color.
  const groups = new Map<number, number>();
  for (const md of modes) {
    if (md.width !== m.width || md.height !== m.height) continue;
    const k = Math.round(md.refreshRate);
    groups.set(k, Math.max(groups.get(k) ?? 0, md.refreshRate));
  }
  const currentGroup = Math.round(m.refreshRate);
  if (!groups.has(currentGroup)) groups.set(currentGroup, m.refreshRate);
  const rates = [...groups.entries()].sort((a, b) => b[0] - a[0]);
  const changeResolution = (key: string) => {
    const [w, h] = key.split("x").map(Number);
    // Al cambiar de resolución, la tasa de refresco más alta disponible.
    const best = Math.max(
      ...modes.filter((md) => md.width === w && md.height === h).map((md) => md.refreshRate),
    );
    onChange({ width: w, height: h, refreshRate: best, scale: nearestValidScale(w, h, m.scale) });
  };

  const maxPixels = resolutions[0] ? resolutions[0].width * resolutions[0].height : 0;
  const maxRate = rates[0]?.[0];
  const scales = validScales(m.width, m.height, m.scale);
  const ch = (k: keyof Monitor) => !!o && o[k] !== m[k];
  const { w: lw, h: lh } = logicalSize(m);
  const exact = isValidScale(m.width, m.height, m.scale);

  return (
    <aside className="panel">
      <header className="panel-head">
        <div className="panel-title">
          {/* Recortado con puntos suspensivos: el nombre completo, en el title. */}
          <h2 title={friendlyName(m)}>{friendlyName(m)}</h2>
          <span className={`chip ${m.disabled ? "chip-off" : detecting ? "chip-warn" : ""}`}>
            {m.disabled ? "Desactivado" : detecting ? "Detectando modo…" : "Activo"}
          </span>
        </div>
        <p className="panel-sub">
          <code>{m.name}</code>
          {m.serial && <span>N.º de serie {m.serial}</span>}
        </p>
      </header>

      <Switch
        label="Usar esta pantalla"
        hint={lastActive ? "Es la única pantalla activa: no se puede desactivar." : undefined}
        checked={!m.disabled}
        disabled={lastActive}
        onChange={(v) => onChange(v ? enablePatch(m) : { disabled: true })}
      />

      <fieldset className="panel-body" disabled={m.disabled}>
        {!isInternal(m) && <DisplayMode m={m} orig={o} monitors={monitors} onChange={onChange} />}

        <Section title="Imagen">
          <Field label="Resolución" changed={ch("width") || ch("height")}>
            <select
              value={resKey(m.width, m.height)}
              disabled={detecting}
              onChange={(e) => changeResolution(e.target.value)}
            >
              {resolutions.map((r) => (
                <option key={resKey(r.width, r.height)} value={resKey(r.width, r.height)}>
                  {hasMode(r) ? `${r.width} × ${r.height}` : m.disabled ? "—" : "Detectando…"}
                  {hasMode(r) && r.width * r.height === maxPixels ? "  (máxima)" : ""}
                </option>
              ))}
            </select>
          </Field>
          <Field label="Frecuencia de actualización" changed={ch("refreshRate")}>
            <select
              value={currentGroup}
              disabled={detecting}
              onChange={(e) => {
                const k = +e.target.value;
                // Si ya está en esa frecuencia, no cambiar la variante.
                if (k !== currentGroup) onChange({ refreshRate: groups.get(k)! });
              }}
            >
              {rates.map(([k]) => (
                <option key={k} value={k}>
                  {detecting ? (m.disabled ? "—" : "Detectando…") : `${k} Hz${k === maxRate ? "  (máxima)" : ""}`}
                </option>
              ))}
            </select>
          </Field>
          <div className="row">
            <Field label="Escala" changed={ch("scale")}>
              <select value={m.scale} disabled={detecting} onChange={(e) => onChange({ scale: +e.target.value })}>
                {scales.map((s) => (
                  <option key={s} value={s}>
                    {Math.round(s * 100)} %
                  </option>
                ))}
              </select>
            </Field>
            <Field label="Rotación" changed={ch("transform")}>
              <select
                value={m.transform}
                disabled={detecting}
                onChange={(e) => onChange({ transform: +e.target.value })}
              >
                {TRANSFORMS.map((t, i) => (
                  <option key={i} value={i}>
                    {t}
                  </option>
                ))}
              </select>
            </Field>
          </div>
          <p className={detecting ? "hint" : exact ? "hint logical" : "warn"}>
            {detecting ? (
              m.disabled ? (
                // Desactivada desde el arranque de Hyprland: no tendrá modo hasta que se use.
                <>Activa «Usar esta pantalla» para elegir su resolución y su frecuencia.</>
              ) : (
                <>Detectando el modo de la pantalla: en cuanto Hyprland lo dé, podrás elegirlo aquí.</>
              )
            ) : exact ? (
              <>
                Se verá como <strong>{lw}×{lh}</strong>
              </>
            ) : (
              <>Esta escala no encaja con la resolución: Hyprland elegirá otra. Elige una de la lista.</>
            )}
          </p>
          <Switch
            label="Frecuencia variable (VRR)"
            hint="Adaptive Sync / FreeSync. Reduce los tirones en juegos y vídeo."
            checked={m.vrr}
            onChange={(v) => onChange({ vrr: v })}
          />
        </Section>

        <Section title="Posición">
          {m.mirror && (
            <p className="hint">
              Al duplicar, la pantalla ocupa la posición de la que copia.
            </p>
          )}
          <fieldset className="row plain" disabled={!!m.mirror}>
            <CoordInput label="X" value={m.x} changed={ch("x")} onCommit={(x) => onChange({ x })} />
            <CoordInput label="Y" value={m.y} changed={ch("y")} onCommit={(y) => onChange({ y })} />
          </fieldset>
          <p className="hint">También puedes arrastrar la pantalla en el lienzo.</p>
        </Section>
      </fieldset>

      <details className="meta-details">
        <summary>Información del monitor</summary>
        <dl className="meta">
          <dt>Conector</dt>
          <dd>{m.name}</dd>
          <dt>Fabricante</dt>
          <dd>{m.make || "—"}</dd>
          <dt>Modelo</dt>
          <dd>{m.model || "—"}</dd>
          <dt>N.º de serie</dt>
          <dd>{m.serial || "—"}</dd>
          <dt>Modos</dt>
          <dd>{m.availableModes.length}</dd>
        </dl>
      </details>

      {/* Al final: llega con un viaje al backend y, más arriba, empujaría lo que ya se ve. */}
      {isInternal(m) && lidAvailable && LID_CARD}
    </aside>
  );
});
