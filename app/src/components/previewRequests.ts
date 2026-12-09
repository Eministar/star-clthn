import { useEffect, useState } from "react";
import { errorMessage } from "../api";

class PreviewQueue {
  private active = 0;
  private pending: (() => void)[] = [];

  constructor(private readonly limit: number) {}

  run<T>(load: () => Promise<T>, signal: AbortSignal): Promise<T> {
    return new Promise<T>((resolve, reject) => {
      const cancel = () => {
        this.pending = this.pending.filter((task) => task !== start);
        reject(signal.reason);
      };
      const start = () => {
        if (signal.aborted) return;
        this.active++;
        Promise.resolve().then(load).then(resolve, reject).finally(() => {
          signal.removeEventListener("abort", cancel);
          this.active--;
          this.drain();
        });
      };
      if (signal.aborted) return reject(signal.reason);
      signal.addEventListener("abort", cancel, { once: true });
      this.pending.push(start);
      this.drain();
    });
  }

  private drain() {
    while (this.active < this.limit && this.pending.length) this.pending.shift()?.();
  }
}

const foreground = new PreviewQueue(2);
const thumbnails = new PreviewQueue(1);

export function usePreviewRequest<T>(
  key: string | null,
  load: () => Promise<T>,
  background = false,
) {
  const [result, setResult] = useState<{ key: string; value?: T; error?: string }>();
  useEffect(() => {
    if (key === null) return;
    const controller = new AbortController();
    (background ? thumbnails : foreground).run(load, controller.signal).then(
      (value) => { if (!controller.signal.aborted) setResult({ key, value }); },
      (error) => { if (!controller.signal.aborted) setResult({ key, error: errorMessage(error) }); },
    );
    return () => controller.abort();
    // The request key identifies all inputs and the data revision.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, background]);
  return result?.key === key ? result : undefined;
}
