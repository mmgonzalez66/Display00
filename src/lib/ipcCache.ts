/** Lecturas del backend compartidas a nivel de módulo. Sobreviven a que el componente que
 *  las pidió se desmonte (el panel se remonta en cada selección), comparten la petición en
 *  vuelo y solo avisan a los suscriptores cuando el contenido cambia de verdad. */

export interface Cached<T> {
  /** Último valor conocido, o `undefined` si aún no ha llegado ninguno. */
  peek(): T | undefined;
  /** El valor guardado si tiene menos de `maxAge` ms; si no (o con `fresh`), lo pide.
   *  Nunca hay dos peticiones en vuelo a la vez: sin `fresh` se comparte la que haya; con
   *  `fresh`, esa empezó antes y puede traer lo de antes, así que se vuelve a leer al acabar. */
  get(opts?: { fresh?: boolean }): Promise<T>;
  /** Guarda un valor conocido por otra vía (p. ej. la respuesta de guardar). */
  set(v: T): void;
  /** Avisa cuando cambia el valor; devuelve la función para darse de baja. */
  subscribe(cb: () => void): () => void;
}

const same = (a: unknown, b: unknown) => a === b || JSON.stringify(a) === JSON.stringify(b);

export function cached<T>(load: () => Promise<T>, maxAge: number, now: () => number = Date.now): Cached<T> {
  let value: T | undefined;
  let has = false;
  let at = -Infinity;
  let inflight: Promise<T> | null = null;
  // La lectura `fresh` que espera a que acabe la que está en vuelo; la comparten todos.
  let queued: Promise<T> | null = null;
  // Cada set() lo sube: una lectura que empezó antes no pisa un valor más reciente.
  let gen = 0;
  const subs = new Set<() => void>();

  const store = (v: T) => {
    at = now();
    if (has && same(value, v)) return; // misma referencia: no re-renderiza
    value = v;
    has = true;
    subs.forEach((cb) => cb());
  };

  const read = (): Promise<T> => {
    const started = gen;
    const p = load().then(
      (v) => {
        if (inflight === p) inflight = null;
        if (gen !== started) return value as T;
        store(v);
        return value as T;
      },
      (e: unknown) => {
        if (inflight === p) inflight = null;
        throw e;
      },
    );
    inflight = p;
    return p;
  };

  return {
    peek: () => value,
    get({ fresh = false } = {}) {
      if (!fresh && has && now() - at < maxAge) return Promise.resolve(value as T);
      if (!inflight) return read();
      if (!fresh) return inflight;
      queued ??= inflight
        .catch(() => {})
        .then(() => {
          queued = null;
          return inflight ?? read();
        });
      return queued;
    },
    set(v) {
      gen++;
      store(v);
    },
    subscribe(cb) {
      subs.add(cb);
      return () => void subs.delete(cb);
    },
  };
}

type VisibilityTarget = Pick<Document, "hidden" | "addEventListener" | "removeEventListener">;

/** Llama a `tick` cada `ms` mientras la ventana se vea; oculta no hace nada y, al volver a
 *  verse, refresca en el acto. Devuelve la función para pararlo. */
export function pollWhileVisible(tick: () => void, ms: number, doc: VisibilityTarget = document): () => void {
  let timer: ReturnType<typeof setInterval> | undefined;
  const stopTimer = () => {
    clearInterval(timer);
    timer = undefined;
  };
  const onVisibility = () => {
    stopTimer();
    if (doc.hidden) return;
    tick();
    timer = setInterval(tick, ms);
  };
  if (!doc.hidden) timer = setInterval(tick, ms);
  doc.addEventListener("visibilitychange", onVisibility);
  return () => {
    stopTimer();
    doc.removeEventListener("visibilitychange", onVisibility);
  };
}
