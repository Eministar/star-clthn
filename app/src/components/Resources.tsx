import { Button, Popover, PopoverTrigger, PopoverSurface, Spinner } from "@fluentui/react-components";
import { useState, useEffect } from "react";
import { invoke } from "@tauri-apps/api/core";
import { api, errorMessage, SourceRow, formatBytes } from "../api";
import { useApp } from "../state";

type Group = {
  collection: string;
  gender: string;
  kind: string;
  slotCode: string;
  items: number;
  bytes: number;
  models: number;
  dictionaries: number;
  flagged: number;
};
export type Path = { source: SourceRow; collection?: string; group?: Group };
function Branch({ source, pick }: { source: SourceRow; pick: (p: Path) => void }) {
  const [open, toggle] = useState(false);
  const [groups, load] = useState<Group[]>();
  const [error, fail] = useState("");
  useEffect(() => {
    if (!open || groups) return;
    let live = true;
    invoke<Group[]>("resource_groups", { source: source.id })
      .then((g) => {
        if (live) load(g);
      })
      .catch((e) => {
        if (live) fail(errorMessage(e));
      });
    return () => {
      live = false;
    };
  }, [open, groups, source.id]);
  const collections = new Map<string, Group[]>();
  for (const g of groups ?? []) {
    if (!collections.has(g.collection)) collections.set(g.collection, []);
    collections.get(g.collection)!.push(g);
  }
  return (
    <details onToggle={(e) => toggle(e.currentTarget.open)}>
      <summary style={{ cursor: "pointer", paddingBlock: 6 }} title={source.rootPath}>
        {source.resourceName} · {source.items} · {formatBytes(source.bytes)}
      </summary>
      {open && (
        <div style={{ paddingLeft: 14 }}>
          <Button appearance="subtle" size="small" onClick={() => pick({ source })}>
            {source.resourceName} · {source.manifestKind}
          </Button>
          <div className="muted" style={{ overflowWrap: "anywhere" }}>
            {source.rootPath}
          </div>
          {error || (!groups && <Spinner size="small" />)}
          {[...collections].map(([collection, rows]) => (
            <details key={collection}>
              <summary style={{ cursor: "pointer", paddingBlock: 4 }}>
                {collection || "–"} · {rows.reduce((n, r) => n + r.items, 0)}
              </summary>
              <Button appearance="subtle" onClick={() => pick({ source, collection })}>
                {collection || "–"} ›
              </Button>
              {rows.map((g) => (
                <div key={JSON.stringify([g.gender, g.kind, g.slotCode])}>
                  <Button
                    size="small"
                    appearance="subtle"
                    onClick={() => pick({ source, collection, group: g })}
                  >
                    {g.gender} › {g.kind} › {g.slotCode} · {g.models} YDD · {g.dictionaries} YTD ·{" "}
                    {formatBytes(g.bytes)} {g.flagged ? "⚠ " + g.flagged : ""}
                  </Button>
                </div>
              ))}
            </details>
          ))}
        </div>
      )}
    </details>
  );
}
export function Resources({ pick }: { pick: (path?: Path) => void }) {
  const app = useApp();
  const [open, toggle] = useState(false);
  const [sources, load] = useState<SourceRow[]>();
  useEffect(() => {
    if (!open) return;
    let live = true;
    load(undefined);
    api
      .listSources()
      .then((s) => {
        if (live) load(s);
      })
      .catch((e) => {
        if (live) {
          toggle(false);
          app.notify("error", errorMessage(e));
        }
      });
    return () => {
      live = false;
    };
  }, [open, app.project?.id, app.dataVersion]);
  function select(p?: Path) {
    pick(p);
    toggle(false);
  }
  return (
    <Popover open={open} onOpenChange={(_, d) => toggle(d.open)} positioning="below-start">
      <PopoverTrigger disableButtonEnhancement>
        <Button>Resource Explorer</Button>
      </PopoverTrigger>
      <PopoverSurface style={{ maxHeight: "65vh", overflow: "auto", width: "min(540px,85vw)" }}>
        <Button size="small" onClick={() => select()}>
          / {app.project?.name}
        </Button>
        {sources ? sources.map((s) => <Branch source={s} key={s.id} pick={select} />) : <Spinner />}
      </PopoverSurface>
    </Popover>
  );
}
