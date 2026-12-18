import { useEffect, useState } from "react";
import { completeOnboarding, lidStatus, scanConflicts, setLidMode } from "../lib/api";
import { lidCache } from "../lib/backendCache";
import { isInternal, type Monitor, type SystemInfo } from "../lib/types";
import { focusInitial, useDialog } from "../lib/useDialog";
import "./dialogs.css";

interface Props {
  info: SystemInfo;
  monitors: Monitor[];
  /** Hace el takeover y devuelve el plan; se aplica al terminar el asistente. */
  onTakeover: () => Promise<Monitor[]>;
  /** Se llama al terminar o saltar; recibe el plan si se activó la autoconfiguración. */
  onFinish: (plan: Monitor[] | null) => void;
  /** Un error que mostrar cuando el asistente ya se ha cerrado. */
  onError: (msg: string) => void;
}

type Step = "welcome" | "system" | "manage" | "lid" | "done";

export function Onboarding({ info, monitors, onTakeover, onFinish, onError }: Props) {
  const laptop = monitors.some(isInternal);
  const [i, setI] = useState(0);
  // Sentido del último cambio de paso: el contenido nuevo entra por ese lado.
  const [dir, setDir] = useState<"fwd" | "back" | null>(null);
  const [conflicts, setConflicts] = useState<number | null>(null);
  const [canTakeover, setCanTakeover] = useState(true);
  const [scanError, setScanError] = useState<string | null>(null);
  const [plan, setPlan] = useState<Monitor[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [lid, setLid] = useState(false);

  const steps: Step[] = ["welcome", "system", ...(canTakeover ? (["manage"] as Step[]) : []), ...(laptop ? (["lid"] as Step[]) : []), "done"];
  const step = steps[Math.min(i, steps.length - 1)];

  useEffect(() => {
    scanConflicts()
      .then((c) => setConflicts(c.length))
      .catch((e) => {
        // Sin poder revisar la configuración no se ofrece gestionarla, pero se dice por qué.
        setCanTakeover(false);
        setScanError(String(e).replace(/^Error:\s*/, ""));
      });
    lidStatus().then((s) => setLid(s.enabled)).catch(() => {});
  }, []);

  const finish = (p: Monitor[] | null = plan) => {
    completeOnboarding().catch((e) =>
      onError(
        `No se pudo guardar que has terminado el asistente (volverá a aparecer): ${String(e).replace(/^Error:\s*/, "")}`,
      ),
    );
    onFinish(p);
  };
  const ref = useDialog<HTMLDivElement>(() => !busy && finish());
  // Al cambiar de paso, los botones del anterior pueden desaparecer con el foco dentro: se
  // lleva al principal del nuevo paso para no dejarlo fuera del asistente. También al
  // terminar una acción: mientras dura, los botones se desactivan y pierden el
  // foco, y si falla el paso no cambia.
  useEffect(() => {
    const el = ref.current;
    if (!busy && el && !el.contains(document.activeElement)) focusInitial(el);
  }, [step, busy, ref]);

  const next = () => {
    setDir("fwd");
    setI((n) => Math.min(n + 1, steps.length - 1));
  };

  const manage = async () => {
    setBusy(true);
    setError(null);
    try {
      setPlan(await onTakeover());
      next();
    } catch (e) {
      setError(String(e).replace(/^Error:\s*/, ""));
    } finally {
      setBusy(false);
    }
  };

  const [lidBusy, setLidBusy] = useState(false);
  const toggleLid = async (on: boolean) => {
    setLid(on);
    setLidBusy(true); // una petición cada vez: respuestas desordenadas dejarían otro valor
    try {
      const s = await setLidMode(on);
      lidCache.set(s); // la tarjeta de la tapa lo enseña ya, sin esperar al siguiente sondeo
      setLid(s.enabled);
    } catch (e) {
      setLid(!on);
      setError(String(e));
    } finally {
      setLidBusy(false);
    }
  };

  return (
    <div className="dlg-backdrop stack">
      <div ref={ref} className="dlg ob" role="dialog" aria-modal="true" aria-labelledby="ob-title">
        <div key={step} className={`ob-body ${dir ? `ob-${dir}` : ""}`}>
          {step === "welcome" && (
            <>
              <img className="ob-logo" src="/logo.svg" alt="" draggable={false} />
              <h2 id="ob-title">Bienvenido a Display00</h2>
              <p>
                Display00 te permite organizar tus pantallas en Hyprland de forma visual:
                arrastra, elige resolución, escala y rotación, y guarda la configuración sin
                tocar archivos a mano. Además recuerda cada monitor y se adapta cuando lo
                conectas o desconectas.
              </p>
            </>
          )}
          {step === "system" && (
            <>
              <h2 id="ob-title">Tu sistema</h2>
              <p>Esto es lo que Display00 ha detectado.</p>
              <dl className="about-list">
                <dt>Hyprland</dt>
                <dd>{info.hyprlandVersion || "desconocida"}</dd>
                <dt>Configuración</dt>
                <dd>{info.flavor === "lua" ? "Lua" : "Clásica (hyprland.conf)"}</dd>
                <dt>Pantallas</dt>
                <dd>{monitors.length}</dd>
                {canTakeover && (
                  <>
                    <dt>Reglas previas</dt>
                    <dd>
                      {conflicts === null
                        ? "Comprobando…"
                        : conflicts === 0
                          ? "Ninguna"
                          : `${conflicts} (podrían chocar con Display00)`}
                    </dd>
                  </>
                )}
                {scanError && (
                  <>
                    <dt>Reglas previas</dt>
                    <dd>No se pudieron revisar: {scanError}</dd>
                  </>
                )}
              </dl>
            </>
          )}
          {step === "manage" && (
            <>
              <span className="ob-badge">Recomendado</span>
              <h2 id="ob-title">Que Display00 gestione tus pantallas</h2>
              <p>
                Display00 desactivará (comentará, sin borrar) las reglas de monitores previas,
                con copia de seguridad, y se encargará de configurar las pantallas al conectarlas.
                Podrás deshacerlo cuando quieras desde Ajustes. Al terminar verás un aviso de
                15 segundos para mantener o revertir la nueva disposición.
              </p>
              {error && <p className="dlg-error" role="alert">{error}</p>}
            </>
          )}
          {step === "lid" && (
            <>
              <h2 id="ob-title">Modo tapa</h2>
              <p>
                Si cierras la tapa con un monitor externo conectado, el portátil puede apagar su
                pantalla y seguir funcionando con el externo.
              </p>
              <div className="dlg-card">
                <label className="toggle">
                  <span className="toggle-text">
                    <strong>Apagar la pantalla del portátil al cerrar la tapa</strong>
                    <small>Puedes cambiarlo más tarde.</small>
                  </span>
                  <input type="checkbox" checked={lid} disabled={lidBusy} onChange={(e) => toggleLid(e.target.checked)} />
                  <span className="toggle-track" />
                </label>
              </div>
              {error && <p className="dlg-error" role="alert">{error}</p>}
            </>
          )}
          {step === "done" && (
            <>
              <h2 id="ob-title">Todo listo</h2>
              <p>
                {plan && plan.length > 0
                  ? "Display00 se encargará de tus pantallas. Ahora verás la nueva disposición para que la mantengas o la reviertas."
                  : plan
                    ? "Display00 se encargará de tus pantallas."
                    : "Ya puedes organizar tus pantallas. Si quieres que Display00 se encargue de ellas, activa la autoconfiguración desde la barra superior."}
              </p>
            </>
          )}
        </div>

        <div className="dlg-foot">
          <div className="ob-dots" role="img" aria-label={`Paso ${i + 1} de ${steps.length}`}>
            {steps.map((s, k) => (
              <span key={s} className={k === i ? "on" : k < i ? "done" : ""} />
            ))}
          </div>
          <span className="spacer" />
          {/* En «manage» ya está «Ahora no»: cuatro salidas en un paso eran demasiadas. */}
          {step !== "done" && step !== "manage" && (
            <button className="ghost" onClick={() => finish()} disabled={busy}>
              Saltar
            </button>
          )}
          {i > 0 && (
            <button onClick={() => { setError(null); setDir("back"); setI(i - 1); }} disabled={busy}>
              Atrás
            </button>
          )}
          {step === "manage" ? (
            <>
              <button onClick={() => { setError(null); next(); }} disabled={busy}>Ahora no</button>
              <button className="primary" onClick={manage} disabled={busy}>
                {busy ? "Activando…" : "Activar"}
              </button>
            </>
          ) : step === "done" ? (
            <button className="primary" onClick={() => finish()}>Empezar</button>
          ) : (
            <button className="primary" onClick={() => { setError(null); next(); }}>Siguiente</button>
          )}
        </div>
      </div>
    </div>
  );
}
