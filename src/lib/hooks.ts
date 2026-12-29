import { useEffect, useRef, useState } from "react";
import { api } from "./ipc";
import { useEngineStore } from "@/stores/engine";
import { useEntitiesStore } from "@/stores/entities";

/** Subscribe once to engine events from the Rust worker (or preview bridge). */
export function useEngineEvents(): void {
  const setStatus = useEngineStore((s) => s.setStatus);
  const setTelemetry = useEngineStore((s) => s.setTelemetry);
  const pushLog = useEngineStore((s) => s.pushLog);
  const pushSnapshot = useEntitiesStore((s) => s.pushSnapshot);

  useEffect(() => {
    let disposed = false;
    let off: (() => void) | null = null;
    void api
      .subscribe({
        onTelemetry: (t) => setTelemetry(t),
        onStatus: (s) => setStatus(s),
        onEntities: (snapshot) => pushSnapshot(snapshot),
        onLog: (sessionId, entry) => pushLog({ sessionId, entry }),
      })
      .then((unsubscribe) => {
        if (disposed) unsubscribe();
        else off = unsubscribe;
      });
    void api
      .engineStatus()
      .then((s) => setStatus(s))
      .catch(() => undefined);
    void api
      .engineTelemetry()
      .then((t) => {
        if (t.ts > 0) setTelemetry(t);
      })
      .catch(() => undefined);
    return () => {
      disposed = true;
      off?.();
    };
  }, [setStatus, setTelemetry, pushLog, pushSnapshot]);
}

export function useMediaQuery(query: string): boolean {
  const [matches, setMatches] = useState(() => (typeof window !== "undefined" ? window.matchMedia(query).matches : false));
  useEffect(() => {
    const mql = window.matchMedia(query);
    const handler = () => setMatches(mql.matches);
    handler();
    mql.addEventListener("change", handler);
    return () => mql.removeEventListener("change", handler);
  }, [query]);
  return matches;
}

export function usePrefersReducedMotion(): boolean {
  return useMediaQuery("(prefers-reduced-motion: reduce)");
}

/** Ticking clock for relative timestamps. */
export function useNow(intervalMs = 30_000): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const id = window.setInterval(() => setNow(Date.now()), intervalMs);
    return () => window.clearInterval(id);
  }, [intervalMs]);
  return now;
}

export function useDebouncedValue<T>(value: T, delayMs: number): T {
  const [debounced, setDebounced] = useState(value);
  useEffect(() => {
    const id = window.setTimeout(() => setDebounced(value), delayMs);
    return () => window.clearTimeout(id);
  }, [value, delayMs]);
  return debounced;
}

/**
 * Smoothly animates a number toward `value` with an ease-out curve.
 * Skips animation entirely when the user prefers reduced motion.
 */
export function useCountUp(value: number, options?: { durationMs?: number; decimals?: number; disabled?: boolean }): number {
  const duration = options?.durationMs ?? 480;
  const decimals = options?.decimals ?? 0;
  const disabled = options?.disabled ?? false;
  const reduce = usePrefersReducedMotion();
  const [display, setDisplay] = useState(value);
  const displayRef = useRef(value);
  const rafRef = useRef<number | null>(null);

  useEffect(() => {
    if (disabled || reduce || !Number.isFinite(value)) {
      displayRef.current = value;
      setDisplay(value);
      return;
    }
    const from = displayRef.current;
    const delta = value - from;
    if (Math.abs(delta) < 10 ** -(decimals + 1)) {
      displayRef.current = value;
      setDisplay(value);
      return;
    }
    const start = performance.now();
    const tick = (now: number) => {
      const t = Math.min(1, (now - start) / duration);
      const eased = 1 - (1 - t) ** 3;
      const next = from + delta * eased;
      displayRef.current = next;
      setDisplay(next);
      if (t < 1) rafRef.current = requestAnimationFrame(tick);
      else {
        displayRef.current = value;
        setDisplay(value);
      }
    };
    rafRef.current = requestAnimationFrame(tick);
    return () => {
      if (rafRef.current !== null) cancelAnimationFrame(rafRef.current);
    };
  }, [value, duration, decimals, disabled, reduce]);

  return display;
}

/** Calls `handler` on pointer down outside the returned ref element. */
export function useClickOutside<T extends HTMLElement>(onOutside: () => void, active = true) {
  const ref = useRef<T | null>(null);
  const cbRef = useRef(onOutside);
  cbRef.current = onOutside;
  useEffect(() => {
    if (!active) return;
    const handler = (event: MouseEvent) => {
      if (ref.current && !ref.current.contains(event.target as Node)) cbRef.current();
    };
    document.addEventListener("mousedown", handler);
    return () => document.removeEventListener("mousedown", handler);
  }, [active]);
  return ref;
}

const FOCUSABLE =
  'a[href], button:not([disabled]), textarea:not([disabled]), input:not([disabled]), select:not([disabled]), [tabindex]:not([tabindex="-1"])';

export function useFocusTrap<T extends HTMLElement>(active: boolean) {
  const ref = useRef<T | null>(null);
  useEffect(() => {
    if (!active) return;
    const container = ref.current;
    if (!container) return;
    const previous = document.activeElement as HTMLElement | null;
    const focusables = Array.from(container.querySelectorAll<HTMLElement>(FOCUSABLE)).filter((el) => el.offsetParent !== null);
    const first = focusables[0];
    first?.focus({ preventScroll: true });
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Tab") return;
      const list = Array.from(container.querySelectorAll<HTMLElement>(FOCUSABLE)).filter((el) => el.offsetParent !== null);
      if (list.length === 0) return;
      const firstEl = list[0] as HTMLElement;
      const lastEl = list[list.length - 1] as HTMLElement;
      if (event.shiftKey && document.activeElement === firstEl) {
        event.preventDefault();
        lastEl.focus();
      } else if (!event.shiftKey && document.activeElement === lastEl) {
        event.preventDefault();
        firstEl.focus();
      }
    };
    container.addEventListener("keydown", onKeyDown);
    return () => {
      container.removeEventListener("keydown", onKeyDown);
      previous?.focus?.({ preventScroll: true });
    };
  }, [active]);
  return ref;
}
