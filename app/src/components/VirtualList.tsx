import { ReactNode, useCallback, useEffect, useRef, useState } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { Page } from "../api";

const PAGE = 200;

/**
 * Lazily loads pages of rows from the backend as the user scrolls.
 * Only visible pages are ever requested; nothing is loaded up-front.
 */
export function usePagedRows<T>(fetchPage: (offset: number, limit: number) => Promise<Page<T>>, deps: unknown[]) {
  const [total, setTotal] = useState<number | null>(null);
  const [version, setVersion] = useState(0);
  const pages = useRef(new Map<number, T[]>());
  const pending = useRef(new Set<number>());
  const generation = useRef(0);
  const [error, setError] = useState<unknown>(null);

  const load = useCallback(
    (pageNo: number) => {
      if (pages.current.has(pageNo) || pending.current.has(pageNo)) return;
      const requestedPages = pending.current;
      requestedPages.add(pageNo);
      const gen = generation.current;
      fetchPage(pageNo * PAGE, PAGE)
        .then((p) => {
          if (gen !== generation.current) return;
          pages.current.set(pageNo, p.rows);
          setTotal(p.total);
          setVersion((v) => v + 1);
        })
        .catch((e) => gen === generation.current && setError(e))
        .finally(() => requestedPages.delete(pageNo));
    },
    // eslint-disable-next-line react-hooks/exhaustive-deps
    deps,
  );

  useEffect(() => {
    generation.current++;
    pages.current = new Map();
    pending.current = new Set();
    setTotal(null);
    setError(null);
    load(0);
  }, [load]);

  const get = useCallback(
    (index: number): T | undefined => {
      const pageNo = Math.floor(index / PAGE);
      const page = pages.current.get(pageNo);
      if (!page) {
        load(pageNo);
        return undefined;
      }
      return page[index - pageNo * PAGE];
    },
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [load, version],
  );

  return { total, get, error, version };
}

export function VirtualList<T>({
  count,
  get,
  rowHeight = 40,
  render,
  version,
}: {
  count: number;
  get: (i: number) => T | undefined;
  rowHeight?: number;
  render: (row: T | undefined, index: number) => ReactNode;
  version: number;
}) {
  const parentRef = useRef<HTMLDivElement>(null);
  const v = useVirtualizer({
    count,
    getScrollElement: () => parentRef.current,
    estimateSize: () => rowHeight,
    overscan: 12,
  });
  return (
    <div ref={parentRef} style={{ flex: 1, minHeight: 0, overflow: "auto" }} data-version={version}>
      <div style={{ height: v.getTotalSize(), position: "relative" }}>
        {v.getVirtualItems().map((vi) => (
          <div
            key={vi.key}
            style={{ position: "absolute", top: 0, left: 0, right: 0, height: vi.size, transform: `translateY(${vi.start}px)` }}
          >
            {render(get(vi.index), vi.index)}
          </div>
        ))}
      </div>
    </div>
  );
}
