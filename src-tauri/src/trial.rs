//! Aplicar con confirmación (como Windows): si no se confirma en [`REVERT_SECS`], se vuelve
//! a la disposición anterior aunque la ventana no se vea.
//!
//! Aquí solo están el estado de la prueba y sus transiciones. Los efectos (aplicar en
//! Hyprland y la marca de prueba que respeta el daemon) llegan en [`Effects`], para poder
//! probar la máquina sin tocar la sesión.

use display00_core::Monitor;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

pub(crate) const REVERT_SECS: u64 = 15;

/// Pausa antes del segundo intento de volver a una disposición (un fallo de `hyprctl`
/// suele ser pasajero: Hyprland ocupado o recargando).
pub(crate) const RETRY_PAUSE: Duration = Duration::from_millis(500);

/// Cambio aplicado y aún sin confirmar.
pub(crate) struct Trial {
    /// Disposición a la que volver (la de antes de la primera prueba sin confirmar).
    previous: Vec<Monitor>,
    /// Lo aplicado, que se guarda al confirmar.
    applied: Vec<Monitor>,
}

#[derive(Default)]
pub(crate) struct Pending {
    /// Cambia con cada transición: un temporizador con otro id ya no vale.
    id: u64,
    trial: Option<Trial>,
}

pub(crate) type PendingState = Mutex<Pending>;

/// Bloqueo tolerante a envenenamiento: un pánico previo no debe inutilizar los comandos.
pub(crate) fn lock(state: &PendingState) -> MutexGuard<'_, Pending> {
    state.lock().unwrap_or_else(|e| e.into_inner())
}

/// Efectos de la prueba.
pub(crate) struct Effects<'a> {
    /// Aplica una disposición en Hyprland.
    pub apply: &'a dyn Fn(&[Monitor]) -> Result<(), String>,
    /// Pone (`true`) o quita la marca de prueba: con ella el daemon no aplica ni aprende.
    pub mark: &'a dyn Fn(bool) -> Result<(), String>,
    /// Pausa antes de reintentar volver a una disposición.
    pub pause: Duration,
}

/// `f`, y si falla, otra vez tras `pause`.
pub(crate) fn retry_once(
    f: impl Fn() -> Result<(), String>,
    pause: Duration,
) -> Result<(), String> {
    f().or_else(|_| {
        std::thread::sleep(pause);
        f()
    })
}

/// Quita la marca de prueba. Si no se puede, el daemon la da por abandonada al caducar y
/// restaura lo recordado: se registra para poder explicarlo.
fn clear_mark(fx: &Effects) {
    if let Err(e) = (fx.mark)(false) {
        eprintln!("Display00: no se pudo quitar la marca de prueba: {e}");
    }
}

/// Tras un `apply` fallido y el intento de volver a la disposición anterior (`back`):
/// el error a mostrar y si se puede quitar la marca de pendiente. Como en
/// [`revert_locked`], si volver atrás también falla la marca se deja (al caducar, el daemon
/// restaura lo recordado en vez de aprender la disposición a medias). Si había otro cambio
/// en prueba, la marca es suya.
fn failed_apply_outcome(
    err: String,
    back: Result<(), String>,
    had_pending: bool,
) -> (String, bool) {
    match back {
        Ok(()) => (err, !had_pending),
        Err(b) => (
            format!("{err}. Tampoco se pudo volver a la disposición anterior: {b}"),
            false,
        ),
    }
}

/// Aplica `monitors` en prueba y devuelve su id (para el temporizador). `live` es lo que
/// hay ahora en Hyprland: la disposición a la que volver, salvo que ya hubiera otra prueba
/// sin confirmar (entonces se conserva la de antes de esa).
///
/// La marca va antes de tocar nada: el daemon no debe aprender el estado intermedio, y sin
/// ella la prueba no es segura (el daemon podría deshacer o aprender el cambio). Un fallo a
/// medias deja la disposición mezclada: se intenta volver a la anterior.
pub(crate) fn begin(
    state: &PendingState,
    live: Vec<Monitor>,
    monitors: Vec<Monitor>,
    fx: &Effects,
) -> Result<u64, String> {
    let previous = match &lock(state).trial {
        Some(t) => t.previous.clone(),
        None => live,
    };
    (fx.mark)(true)
        .map_err(|e| format!("No se pudo preparar la prueba de {REVERT_SECS} s: {e}"))?;
    if let Err(e) = (fx.apply)(&monitors) {
        let back = retry_once(|| (fx.apply)(&previous), fx.pause);
        let (err, clear) = failed_apply_outcome(e, back, lock(state).trial.is_some());
        if clear {
            clear_mark(fx);
        }
        return Err(err);
    }
    // Renueva la marca: la prueba empieza ahora, no cuando empezó a aplicarse. Si falla,
    // sigue la de antes (su plazo cubre de sobra la prueba).
    if let Err(e) = (fx.mark)(true) {
        eprintln!("Display00: no se pudo renovar la marca de prueba: {e}");
    }
    let mut p = lock(state);
    p.id += 1;
    p.trial = Some(Trial {
        previous,
        applied: monitors,
    });
    Ok(p.id)
}

/// Confirma la prueba: `save` guarda lo aplicado y devuelve la ruta del fichero. La marca
/// se quita siempre, también si no había nada que confirmar (una marca huérfana).
pub(crate) fn confirm(
    state: &PendingState,
    save: impl FnOnce(Vec<Monitor>) -> Result<String, String>,
    fx: &Effects,
) -> Result<String, String> {
    let applied = {
        let mut p = lock(state);
        p.id += 1;
        p.trial.take().map(|t| t.applied)
    };
    let result = match applied {
        None => Err("No hay cambios pendientes de confirmar".to_string()),
        Some(monitors) => save(monitors),
    };
    clear_mark(fx);
    result
}

/// Deshace la prueba (si la hay) con el bloqueo ya tomado. La marca de prueba se quita
/// DESPUÉS de revertir, para que el daemon no aprenda el estado intermedio. Si la
/// reversión falla (tras un reintento) la marca se deja: al caducar, el daemon restaura lo
/// recordado en vez de dar por bueno un estado sin confirmar.
pub(crate) fn revert_locked(p: &mut Pending, fx: &Effects) -> Option<Result<(), String>> {
    p.id += 1;
    let previous = p.trial.take()?.previous;
    let r = retry_once(|| (fx.apply)(&previous), fx.pause);
    if r.is_ok() {
        clear_mark(fx);
    }
    Some(r)
}

/// Deshace la prueba ahora mismo (botón «Revertir»). Sin prueba, quita una marca huérfana.
pub(crate) fn revert(state: &PendingState, fx: &Effects) -> Result<(), String> {
    match revert_locked(&mut lock(state), fx) {
        Some(r) => r,
        None => {
            clear_mark(fx);
            Ok(())
        }
    }
}

/// Fin del plazo de la prueba `id`: la deshace si sigue siendo la vigente (no se confirmó,
/// revirtió ni sustituyó por otra). `None` si no había nada que hacer.
pub(crate) fn expire(state: &PendingState, id: u64, fx: &Effects) -> Option<Result<(), String>> {
    let mut p = lock(state);
    if p.id != id {
        return None;
    }
    revert_locked(&mut p, fx)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    /// Hyprland y la marca simulados: anota lo aplicado y deja fallar las próximas
    /// `fail` aplicaciones.
    #[derive(Default)]
    struct Fake {
        applied: RefCell<Vec<String>>,
        fail: Cell<usize>,
        marked: Cell<bool>,
        mark_fails: Cell<bool>,
    }

    impl Fake {
        fn apply(&self, ms: &[Monitor]) -> Result<(), String> {
            if self.fail.get() > 0 {
                self.fail.set(self.fail.get() - 1);
                return Err("hyprctl falló".into());
            }
            self.applied.borrow_mut().push(names(ms));
            Ok(())
        }
        fn mark(&self, on: bool) -> Result<(), String> {
            if self.mark_fails.get() {
                return Err("sin carpeta de ejecución".into());
            }
            self.marked.set(on);
            Ok(())
        }
        fn log(&self) -> Vec<String> {
            self.applied.borrow().clone()
        }
    }

    fn names(ms: &[Monitor]) -> String {
        ms.iter()
            .map(|m| format!("{}@{}", m.name, m.x))
            .collect::<Vec<_>>()
            .join(",")
    }

    fn at(x: i32) -> Vec<Monitor> {
        vec![
            serde_json::from_value(serde_json::json!({
                "name": "DP-1", "width": 1920, "height": 1080, "refreshRate": 60.0, "x": x
            }))
            .unwrap(),
        ]
    }

    /// Ejecuta `f` con los efectos de `fake` (sin pausas).
    fn with<R>(fake: &Fake, f: impl FnOnce(&Effects) -> R) -> R {
        let apply = |ms: &[Monitor]| fake.apply(ms);
        let mark = |on: bool| fake.mark(on);
        f(&Effects {
            apply: &apply,
            mark: &mark,
            pause: Duration::ZERO,
        })
    }

    #[test]
    fn confirmar_guarda_lo_aplicado_y_quita_la_marca() {
        let (fake, state) = (Fake::default(), PendingState::default());
        with(&fake, |fx| {
            let id = begin(&state, at(0), at(100), fx).unwrap();
            assert!(fake.marked.get());
            let saved = confirm(&state, |ms| Ok(names(&ms)), fx);
            assert_eq!(saved, Ok("DP-1@100".to_string()));
            // El temporizador de la prueba confirmada ya no revierte nada.
            assert!(expire(&state, id, fx).is_none());
        });
        assert!(!fake.marked.get());
        assert_eq!(fake.log(), ["DP-1@100"]);
    }

    #[test]
    fn al_caducar_se_vuelve_a_lo_anterior() {
        let (fake, state) = (Fake::default(), PendingState::default());
        with(&fake, |fx| {
            let id = begin(&state, at(0), at(100), fx).unwrap();
            assert_eq!(expire(&state, id, fx), Some(Ok(())));
            // Ya no hay nada que confirmar.
            assert!(confirm(&state, |_| Ok(String::new()), fx).is_err());
        });
        assert_eq!(fake.log(), ["DP-1@100", "DP-1@0"]);
        assert!(!fake.marked.get());
    }

    #[test]
    fn el_temporizador_de_una_prueba_sustituida_no_revierte() {
        let (fake, state) = (Fake::default(), PendingState::default());
        with(&fake, |fx| {
            let first = begin(&state, at(0), at(100), fx).unwrap();
            // Segundo cambio sin confirmar: Hyprland ya muestra el primero.
            let second = begin(&state, at(100), at(200), fx).unwrap();
            assert!(expire(&state, first, fx).is_none());
            // Al caducar el segundo se vuelve a la disposición de antes del PRIMERO.
            assert_eq!(expire(&state, second, fx), Some(Ok(())));
        });
        assert_eq!(fake.log(), ["DP-1@100", "DP-1@200", "DP-1@0"]);
    }

    #[test]
    fn si_revertir_falla_dos_veces_la_marca_se_queda() {
        let (fake, state) = (Fake::default(), PendingState::default());
        with(&fake, |fx| {
            begin(&state, at(0), at(100), fx).unwrap();
            fake.fail.set(2);
            let r = revert(&state, fx);
            assert_eq!(r, Err("hyprctl falló".to_string()));
        });
        // El daemon la verá caducar y restaurará lo recordado.
        assert!(fake.marked.get());
        assert_eq!(fake.log(), ["DP-1@100"]);
    }

    #[test]
    fn revertir_se_reintenta_una_vez() {
        let (fake, state) = (Fake::default(), PendingState::default());
        with(&fake, |fx| {
            begin(&state, at(0), at(100), fx).unwrap();
            fake.fail.set(1);
            assert_eq!(revert(&state, fx), Ok(()));
        });
        assert!(!fake.marked.get());
        assert_eq!(fake.log(), ["DP-1@100", "DP-1@0"]);
    }

    #[test]
    fn confirmar_sin_nada_pendiente_es_un_error_y_quita_la_marca() {
        let (fake, state) = (Fake::default(), PendingState::default());
        fake.marked.set(true); // marca huérfana (la app murió a mitad de una prueba)
        with(&fake, |fx| {
            let r = confirm(&state, |_| panic!("no hay nada que guardar"), fx);
            assert_eq!(r, Err("No hay cambios pendientes de confirmar".to_string()));
        });
        assert!(!fake.marked.get());
    }

    #[test]
    fn revertir_sin_nada_pendiente_quita_una_marca_huerfana() {
        let (fake, state) = (Fake::default(), PendingState::default());
        fake.marked.set(true);
        with(&fake, |fx| assert_eq!(revert(&state, fx), Ok(())));
        assert!(!fake.marked.get());
        assert!(fake.log().is_empty());
    }

    #[test]
    fn un_fallo_al_aplicar_vuelve_atras_y_quita_la_marca() {
        let (fake, state) = (Fake::default(), PendingState::default());
        fake.fail.set(1);
        with(&fake, |fx| {
            let r = begin(&state, at(0), at(100), fx);
            assert_eq!(r, Err("hyprctl falló".to_string()));
            // No queda prueba: nada que confirmar.
            assert!(confirm(&state, |_| Ok(String::new()), fx).is_err());
        });
        assert_eq!(fake.log(), ["DP-1@0"]);
        assert!(!fake.marked.get());
    }

    #[test]
    fn un_fallo_al_aplicar_con_otra_prueba_en_curso_deja_su_marca() {
        let (fake, state) = (Fake::default(), PendingState::default());
        with(&fake, |fx| {
            let first = begin(&state, at(0), at(100), fx).unwrap();
            fake.fail.set(1);
            assert!(begin(&state, at(100), at(200), fx).is_err());
            assert!(fake.marked.get(), "la marca es de la prueba anterior");
            // La primera prueba sigue vigente y su temporizador la deshace.
            assert_eq!(expire(&state, first, fx), Some(Ok(())));
        });
        assert_eq!(fake.log(), ["DP-1@100", "DP-1@0", "DP-1@0"]);
        assert!(!fake.marked.get());
    }

    #[test]
    fn si_tampoco_se_puede_volver_atras_la_marca_se_queda() {
        let (fake, state) = (Fake::default(), PendingState::default());
        fake.fail.set(3);
        with(&fake, |fx| {
            let e = begin(&state, at(0), at(100), fx).unwrap_err();
            assert!(e.contains("Tampoco se pudo volver"), "{e}");
        });
        assert!(fake.marked.get());
        assert!(fake.log().is_empty());
    }

    #[test]
    fn sin_marca_no_se_aplica_nada() {
        let (fake, state) = (Fake::default(), PendingState::default());
        fake.mark_fails.set(true);
        with(&fake, |fx| {
            let e = begin(&state, at(0), at(100), fx).unwrap_err();
            assert!(
                e.starts_with("No se pudo preparar la prueba de 15 s"),
                "{e}"
            );
        });
        assert!(fake.log().is_empty());
    }

    /// Regresión: si aplicar fallaba y volver atrás también, el segundo error se descartaba
    /// y se quitaba la marca de pendiente, así que el daemon aprendía la disposición a
    /// medias. Como en `revert_locked`, la marca se deja y el error lo cuenta.
    #[test]
    fn el_error_cuenta_los_dos_fallos() {
        let (err, clear) = failed_apply_outcome("falla A".into(), Err("falla B".into()), false);
        assert!(!clear, "la marca debe quedarse");
        assert!(err.contains("falla A") && err.contains("falla B"), "{err}");
    }

    #[test]
    fn si_se_vuelve_atras_la_marca_se_quita_salvo_cambio_pendiente() {
        assert_eq!(
            failed_apply_outcome("falla A".into(), Ok(()), false),
            ("falla A".to_string(), true)
        );
        // Otro cambio sigue en prueba: su marca no es nuestra.
        assert_eq!(
            failed_apply_outcome("falla A".into(), Ok(()), true),
            ("falla A".to_string(), false)
        );
    }

    #[test]
    fn volver_atras_se_reintenta_una_vez() {
        let calls = Cell::new(0);
        let flaky = || {
            calls.set(calls.get() + 1);
            if calls.get() == 1 {
                Err("ocupado".to_string())
            } else {
                Ok(())
            }
        };
        assert_eq!(retry_once(flaky, Duration::ZERO), Ok(()));
        assert_eq!(calls.get(), 2);
        calls.set(0);
        let broken = || {
            calls.set(calls.get() + 1);
            Err::<(), _>("roto".to_string())
        };
        assert_eq!(retry_once(broken, Duration::ZERO), Err("roto".to_string()));
        assert_eq!(calls.get(), 2);
    }
}
